//! Career start, home country, home region, and home city menu states
//! (port of `freight_fate/states/main_menu_career.py`).

use std::collections::BTreeMap;

use ff_core::data::regions::{
    canada_picker_group, canada_picker_kind, canada_picker_label, region_label,
    CanadianDivisionKind,
};
use ff_core::models::carriers::{home_terminal_city_for, is_offerable_home_city};
use ff_core::models::profile::{
    find_save_path, is_pre_1_9_save_file, newer_career_file, Profile, DEFAULT_CITY,
};
use ff_core::models::start_options::{
    apply_start_option, hiring_carrier_count_for_home_city, hiring_carrier_for_option,
    start_option, start_options_for_home_city, CareerStartOption,
};

use crate::app::{GameContext, Say};
use crate::impl_state_for_menu;
use crate::states::base::{Menu, MenuCore, MenuItem};
use crate::states::main_menu::{first_day_orientation_message, first_state_after_career_creation};

/// Region label suited to a menu item and first-letter jump.
///
/// The spoken labels read naturally as prose ("in the Great Lakes"), but a
/// list where every entry starts with "the" defeats type-ahead, so the
/// leading article is dropped for menu display.
pub fn region_menu_name(region: &str) -> String {
    if region == ALASKA_PICKER_REGION {
        return "Alaska".to_string();
    }
    if let Some(label) = canada_picker_label(region) {
        return label.to_string();
    }
    let label = region_label(region)
        .map(str::to_string)
        .unwrap_or_else(|| region.replace('_', " "));
    match label.strip_prefix("the ") {
        Some(rest) => rest.to_string(),
        None => label,
    }
}

pub(super) const TERMINAL_HINT: &str =
    "Your truck may start at a carrier terminal in another city.";

/// Choose among the carriers that hire in the picked home city.
///
/// The last step of a new career: country, region, then home city, then
/// this list.
/// Only carriers that hire there are listed (nationals across the lower 48,
/// regionals within their hiring radius), and each row says where the truck
/// starts -- the carrier's nearest terminal, where new hires do orientation
/// and truck assignment.
pub struct CareerStartState {
    menu: MenuCore<Self>,
    pub driver_name: String,
    /// Resolved key of the picked home city.
    pub home_city: String,
    options: Vec<&'static CareerStartOption>,
}

impl CareerStartState {
    pub fn new(ctx: &GameContext, driver_name: &str, home_city: &str) -> Self {
        let home_city = ctx.world.resolve_city_key(home_city);
        let options = start_options_for_home_city(ctx.world, &home_city);
        Self {
            menu: MenuCore::new("Career start").with_intro_help("Enter selects, Escape goes back."),
            driver_name: driver_name.to_string(),
            home_city,
            options,
        }
    }

    pub fn intro_help(&self) -> &str {
        &self.menu.intro_help
    }

    /// How many distinct carriers hire in this home city.
    pub fn carrier_count(&self, ctx: &GameContext) -> usize {
        hiring_carrier_count_for_home_city(ctx.world, &self.home_city)
    }

    /// Start option keys offered for this home city, in menu order.
    pub fn option_keys(&self) -> Vec<&'static str> {
        self.options.iter().map(|o| o.key).collect()
    }

    fn pick(&mut self, ctx: &mut GameContext, key: &str) {
        let name = self.driver_name.clone();
        // Loading over a same-named 1.9 career is a deliberate restart, but a
        // same-named career from an earlier version must never be overwritten:
        // the legacy notice just promised that save stays safe on disk for
        // 1.8, and this is the only path that could break the promise.
        if let Some(same_name) = find_save_path(&name) {
            if let Some(newer) = newer_career_file(&same_name) {
                ctx.audio.play("ui/error");
                ctx.say(&format!(
                    "There is already a career named {name} from Freight Fate {}. \
                     That save stays as it is, so this career needs a different driver name. \
                     Escape goes back to change it.",
                    newer.line
                ));
                return;
            }
            if is_pre_1_9_save_file(&same_name) {
                ctx.audio.play("ui/error");
                ctx.say(&format!(
                    "There is already a career named {name} from an earlier version of Freight Fate. That save stays as it is, so this career needs a different driver name. Escape goes back to change it."
                ));
                return;
            }
        }
        ctx.audio.play("ui/menu_select");
        let existing: Vec<String> = Profile::list_saves()
            .iter()
            .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()))
            .collect();
        let option = start_option(Some(key));
        // The picked home city seeds the home terminal; apply_start_option
        // then moves the truck to that carrier terminal.
        let mut profile = Profile::named_in(&name, &self.home_city);
        apply_start_option(&mut profile, option);
        // Use the actual assignment, including a lease or a start without a terminal.
        let location = if profile.home_city != profile.current_city {
            let home = ctx.world.spoken_city(&profile.home_city, None);
            let city = ctx.world.spoken_city(&profile.current_city, Some(true));
            format!("Your home is {home}. Your truck starts in {city}. ")
        } else {
            String::new()
        };
        if let Err(e) = profile.save() {
            log::error!("Could not save the profile: {e}");
        }
        ctx.profile = Some(profile);
        // Drop the whole new-career chain without re-entering any of it: each
        // revealed picker would otherwise announce itself again on the way past.
        ctx.pop_state_with(true, false); // this carrier picker
        ctx.pop_state_with(true, false); // city picker
        ctx.pop_state_with(true, false); // region picker
        ctx.pop_state_with(true, false); // country picker
        ctx.pop_state_with(true, false); // name entry
        let loaded_over = if existing.contains(&name.to_lowercase()) {
            format!("Loaded over existing driver named {name}. ")
        } else {
            String::new()
        };
        // Welcome first, then whatever comes next -- every state announces
        // itself on entry, so speaking this after the push meant one of the two
        // lines was always cut off. Cutting the city menu's "parked at" was
        // harmless because the welcome repeats it; cutting the orinks.net offer
        // left the player being asked a question they never heard. Both states
        // built here queue their announcement behind this line.
        let message = first_day_orientation_message(ctx, &(loaded_over + &location));
        ctx.say(&message);
        let next = first_state_after_career_creation(ctx);
        ctx.push_shared(next);
    }
}

impl Menu for CareerStartState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn enter(&mut self, ctx: &mut GameContext) {
        // The start rows speak in the units of the home city being picked
        // (Automatic), as every screen in town does: kilometers for Toronto.
        let country = ctx
            .world
            .cities
            .get(&self.home_city)
            .map(|city| city.country.clone())
            .unwrap_or_default();
        ctx.settings
            .move_units(ff_core::units::UnitsEvent::ScreenAt(country));
        crate::states::base::default_enter(self, ctx);
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        let place = ctx.world.spoken_city(&self.home_city, Some(true));
        let count = hiring_carrier_count_for_home_city(ctx.world, &self.home_city);
        let noun = if count == 1 {
            "carrier hires"
        } else {
            "carriers hire"
        };
        ctx.say(&format!(
            "Career start. Your home is {place}. {count} {noun} here."
        ));
        let current = self.current_text(ctx);
        ctx.say_with(current, Say::queued().review(false));
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        self.options
            .iter()
            .map(|option| {
                let key = option.key;
                let terminal = hiring_carrier_for_option(option).and_then(|c| {
                    let home = home_terminal_city_for(Some(c), ctx.world, &self.home_city)?;
                    c.terminal_name(ctx.world, &home)
                });
                let starts = terminal
                    .map(|t| format!(" Truck starts at {t}."))
                    .unwrap_or_default();
                let menu_summary = option.summary_in(&ctx.settings);
                MenuItem::new(
                    format!("{}. {}{starts}", option.label, menu_summary),
                    move |s: &mut Self, ctx| s.pick(ctx, key),
                )
                // `pick` plays the select sound, or the error sound when a
                // same-named older or newer career refuses the start.
                .select_sound(None)
                .help(format!("{}{starts}", option.help_in(&ctx.settings)))
            })
            .collect()
    }
}

impl_state_for_menu!(CareerStartState);

/// The country a new career's home is in: the first of the new-career
/// pickers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeCountry {
    UnitedStates,
    Canada,
}

impl HomeCountry {
    /// The country a picker row key ([`picker_region`]) belongs to.
    pub fn of_region(region: &str) -> Self {
        if canada_picker_label(region).is_some() {
            HomeCountry::Canada
        } else {
            HomeCountry::UnitedStates
        }
    }

    /// The country a city is in.
    pub fn of_city(city: &ff_core::data::world_models::City) -> Self {
        if city.country.eq_ignore_ascii_case("CA") {
            HomeCountry::Canada
        } else {
            HomeCountry::UnitedStates
        }
    }
}

/// Pick the country where a brand-new career begins.
///
/// The first of four levels: the country opens a [`HomeTerminalState`]
/// listing that country's regions (the United States) or provinces and
/// territories (Canada), then a [`HomeCityState`], then the carriers that
/// hire there. The focus starts on the country of [`DEFAULT_CITY`].
pub struct HomeCountryState {
    menu: MenuCore<Self>,
    pub driver_name: String,
    cities_by_region: BTreeMap<String, Vec<String>>,
}

impl HomeCountryState {
    pub fn new(ctx: &GameContext, driver_name: &str) -> Self {
        let cities_by_region = offerable_cities_by_region(ctx);
        let mut menu = MenuCore::new("Home country")
            .with_intro_help(
                "Up and Down, Home and End, or a typed letter pick a country. Enter opens it, Escape goes back.",
            )
            .with_touch_help(
                "Flick right or left to pick a country. Double tap opens it. Flick down with two fingers to go back.",
            );
        let default = ctx
            .world
            .cities
            .get(DEFAULT_CITY)
            .map(HomeCountry::of_city)
            .unwrap_or(HomeCountry::UnitedStates);
        let state = Self {
            menu: MenuCore::default(),
            driver_name: driver_name.to_string(),
            cities_by_region,
        };
        if let Some(index) = state.countries().iter().position(|c| *c == default) {
            menu.index = index;
        }
        Self { menu, ..state }
    }

    /// The countries with an offerable home city, in menu order.
    pub fn countries(&self) -> Vec<HomeCountry> {
        [HomeCountry::UnitedStates, HomeCountry::Canada]
            .into_iter()
            .filter(|c| self.regions_in(*c).next().is_some())
            .collect()
    }

    fn regions_in(&self, country: HomeCountry) -> impl Iterator<Item = &String> + '_ {
        self.cities_by_region
            .keys()
            .filter(move |r| HomeCountry::of_region(r) == country)
    }

    /// Every city the new-career pickers offer, in both countries.
    pub fn offered_cities(&self) -> Vec<String> {
        self.cities_by_region.values().flatten().cloned().collect()
    }

    fn pick(&mut self, ctx: &mut GameContext, country: HomeCountry) {
        ctx.push_state(HomeTerminalState::new(ctx, &self.driver_name, country));
    }

    /// The Canada row's label and help: how many provinces and territories
    /// have a home city.
    fn canada_row(&self) -> (String, String) {
        let (mut p, mut t) = (0, 0);
        for region in self.regions_in(HomeCountry::Canada) {
            match canada_picker_kind(region) {
                Some(CanadianDivisionKind::Territory) => t += 1,
                _ => p += 1,
            }
        }
        canada_country_row(p, t)
    }
}

/// The Canada row of the Home country menu for `p` provinces and `t`
/// territories with a home city. Each count is a whole sentence, so a
/// catalog has every form.
fn canada_country_row(p: usize, t: usize) -> (String, String) {
    let n = p + t;
    let label = match (n, t) {
        (1, 0) => "Canada, 1 province".to_string(),
        (n, 0) => format!("Canada, {n} provinces"),
        (n, _) => format!("Canada, {n} provinces and territories"),
    };
    let help = match (p, t) {
        (1, 0) => "Home cities in 1 province.".to_string(),
        (p, 0) => format!("Home cities in {p} provinces."),
        (1, 1) => "Home cities in 1 province and 1 territory.".to_string(),
        (1, t) => format!("Home cities in 1 province and {t} territories."),
        (p, 1) => format!("Home cities in {p} provinces and 1 territory."),
        (p, t) => format!("Home cities in {p} provinces and {t} territories."),
    };
    (label, help)
}

impl Menu for HomeCountryState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        ctx.say("Home country for your new career.");
        let current = self.current_text(ctx);
        ctx.say_with(current, Say::queued().review(false));
    }

    fn build_items(&mut self, _ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        self.countries()
            .into_iter()
            .map(|country| {
                let (label, help) = match country {
                    HomeCountry::UnitedStates => {
                        let n = self.regions_in(country).count();
                        (
                            format!("United States, {n} regions"),
                            format!("{n} home regions where a carrier is hiring."),
                        )
                    }
                    HomeCountry::Canada => self.canada_row(),
                };
                MenuItem::new(label, move |s: &mut Self, ctx| s.pick(ctx, country)).help(help)
            })
            .collect()
    }
}

impl_state_for_menu!(HomeCountryState);

/// Pick the region of the country where a brand-new career begins.
///
/// Region selection is the second of four levels: choosing a region opens
/// a [`HomeCityState`] listing only that region's offerable home cities,
/// then the carriers that hire there. Only cities where some carrier hires
/// (`is_offerable_home_city`) are listed. In the United States, Alaska has
/// its own row ([`ALASKA_PICKER_REGION`]); Canada lists one row per
/// province or territory. A region with no offerable city is left out.
pub struct HomeTerminalState {
    menu: MenuCore<Self>,
    pub driver_name: String,
    pub country: HomeCountry,
    cities_by_region: BTreeMap<String, Vec<String>>,
    regions: Vec<String>,
}

impl HomeTerminalState {
    pub fn new(ctx: &GameContext, driver_name: &str, country: HomeCountry) -> Self {
        let cities_by_region: BTreeMap<String, Vec<String>> = offerable_cities_by_region(ctx)
            .into_iter()
            .filter(|(region, _)| HomeCountry::of_region(region) == country)
            .collect();
        let mut regions: Vec<String> = cities_by_region.keys().cloned().collect();
        regions.sort_by_key(|r| region_menu_name(r));
        let mut menu = match country {
            HomeCountry::UnitedStates => MenuCore::new("Home region").with_intro_help(
                "Up and Down, Home and End, or a typed letter pick a region. Enter opens its home cities, Escape goes back.",
            ),
            HomeCountry::Canada => MenuCore::new("Home province or territory")
                .with_intro_help(
                    "Up and Down, Home and End, or a typed letter pick a province or territory. Enter opens its home cities, Escape goes back.",
                )
                .with_touch_help(
                    "Flick right or left to pick a province or territory. Double tap opens its home cities. Flick down with two fingers to go back.",
                ),
        };
        let default = ctx.world.cities.get(DEFAULT_CITY).map(picker_region);
        if let Some(index) = default.and_then(|d| regions.iter().position(|r| *r == d)) {
            menu.index = index;
        }
        Self {
            menu,
            driver_name: driver_name.to_string(),
            country,
            cities_by_region,
            regions,
        }
    }

    /// Every city this picker offers, across its regions.
    pub fn offered_cities(&self) -> Vec<String> {
        self.cities_by_region.values().flatten().cloned().collect()
    }

    fn pick_region(&mut self, ctx: &mut GameContext, region: &str) {
        let cities = self
            .cities_by_region
            .get(region)
            .cloned()
            .unwrap_or_default();
        ctx.push_state(HomeCityState::new(ctx, &self.driver_name, region, &cities));
    }
}

/// A Canadian row's help: the province or territory, which it is, and how
/// many home cities it has. Whole sentences, so a catalog has each form.
fn canadian_row_help(region: &str, count: usize) -> String {
    let name = region_menu_name(region);
    let territory = canada_picker_kind(region) == Some(CanadianDivisionKind::Territory);
    match (territory, region == "ca_northwest_territories", count) {
        (_, true, 1) => {
            "The Northwest Territories, a territory. 1 home city where a carrier is hiring."
                .to_string()
        }
        (_, true, count) => format!(
            "The Northwest Territories, a territory. {count} home cities where a carrier is hiring."
        ),
        (true, false, 1) => {
            format!("{name}, a territory. 1 home city where a carrier is hiring.")
        }
        (true, false, count) => {
            format!("{name}, a territory. {count} home cities where a carrier is hiring.")
        }
        (false, false, 1) => {
            format!("{name}, a province. 1 home city where a carrier is hiring.")
        }
        (false, false, count) => {
            format!("{name}, a province. {count} home cities where a carrier is hiring.")
        }
    }
}

/// The home region picker's row for Alaska. The map files Alaska under the
/// Pacific Northwest for weather, so a player looking for Anchorage found it
/// only inside that region; the picker gives it a row of its own.
pub const ALASKA_PICKER_REGION: &str = "alaska";

/// The region a home city is listed under in the picker: Alaska and each
/// Canadian province or territory have rows of their own, worked out from
/// the state or province; every other city its weather region.
pub(crate) fn picker_region(city: &ff_core::data::world_models::City) -> String {
    if city.state_code.eq_ignore_ascii_case("AK") {
        ALASKA_PICKER_REGION.to_string()
    } else if let Some(group) = city
        .country
        .eq_ignore_ascii_case("CA")
        .then(|| canada_picker_group(&city.state_code))
        .flatten()
    {
        group.to_string()
    } else {
        city.region.clone()
    }
}

/// Offerable home cities (some carrier hires there), grouped by picker
/// region ([`picker_region`]) and sorted by name.
pub fn offerable_cities_by_region(ctx: &GameContext) -> BTreeMap<String, Vec<String>> {
    let mut by_region: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for city in ctx.world.cities.values() {
        // Some carrier hires here, and a start option offers that carrier.
        if !is_offerable_home_city(ctx.world, &city.key)
            || start_options_for_home_city(ctx.world, &city.key).is_empty()
        {
            continue;
        }
        by_region
            .entry(picker_region(city))
            .or_default()
            .push(city.key.clone());
    }
    for keys in by_region.values_mut() {
        keys.sort_by_key(|k| ctx.world.cities[k].name.clone());
    }
    by_region
}

impl Menu for HomeTerminalState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        ctx.say(match self.country {
            HomeCountry::UnitedStates => "Home region for your new career.",
            HomeCountry::Canada => "Home province or territory for your new career.",
        });
        let current = self.current_text(ctx);
        ctx.say_with(current, Say::queued().review(false));
    }

    fn build_items(&mut self, _ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let mut items = Vec::new();
        for region in &self.regions {
            // The region is a name; the count is words a catalog has whole.
            let place = region_menu_name(region);
            let count = self.cities_by_region[region].len();
            let (label, help) = if count == 1 {
                (
                    format!("{place}, 1 city"),
                    format!("{place}, 1 home city where a carrier is hiring."),
                )
            } else {
                (
                    format!("{place}, {count} cities"),
                    format!("{place}, {count} home cities where a carrier is hiring."),
                )
            };
            let help = match self.country {
                HomeCountry::UnitedStates => help,
                HomeCountry::Canada => canadian_row_help(region, count),
            };
            let r = region.clone();
            items.push(
                MenuItem::new(label, move |s: &mut Self, ctx| s.pick_region(ctx, &r)).help(help),
            );
        }
        items
    }
}

impl_state_for_menu!(HomeTerminalState);

/// Pick the home city within a chosen region; the carrier comes next.
pub struct HomeCityState {
    menu: MenuCore<Self>,
    pub driver_name: String,
    pub region: String,
    cities: Vec<String>,
}

impl HomeCityState {
    pub fn new(ctx: &GameContext, driver_name: &str, region: &str, city_names: &[String]) -> Self {
        // Only offerable home cities, even when a caller passes others.
        let cities: Vec<String> = city_names
            .iter()
            .map(|c| ctx.world.resolve_city_key(c))
            .filter(|c| is_offerable_home_city(ctx.world, c))
            .collect();
        let mut menu = MenuCore::new("Home city").with_intro_help(
            "Up and Down, Home and End, or a typed letter pick your home city. Enter lists the carriers hiring there, Escape goes back.",
        );
        if let Some(index) = cities.iter().position(|c| c == DEFAULT_CITY) {
            menu.index = index;
        }
        Self {
            menu,
            driver_name: driver_name.to_string(),
            region: region.to_string(),
            cities,
        }
    }

    /// The home cities this picker lists (resolved keys).
    pub fn cities(&self) -> &[String] {
        &self.cities
    }

    fn pick(&mut self, ctx: &mut GameContext, city: &str) {
        ctx.push_state(CareerStartState::new(ctx, &self.driver_name, city));
    }
}

impl Menu for HomeCityState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        let region = region_menu_name(&self.region);
        let heading = format!("{region} home cities.");
        ctx.say(&[heading.as_str(), TERMINAL_HINT].join(" "));
        let current = self.current_text(ctx);
        ctx.say_with(current, Say::queued().review(false));
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let mut items = Vec::new();
        for key in &self.cities {
            let Some(city) = ctx.world.cities.get(key) else {
                continue;
            };
            let place = city.spoken_qualified();
            // A region spans states, so its rows name the state; inside one
            // province or territory the city name is the row, and the help
            // keeps the full place.
            let label = match HomeCountry::of_region(&self.region) {
                HomeCountry::Canada => city.name.clone(),
                HomeCountry::UnitedStates => place.clone(),
            };
            let count = hiring_carrier_count_for_home_city(ctx.world, key);
            let noun = if count == 1 {
                "carrier hires"
            } else {
                "carriers hire"
            };
            let k = key.clone();
            items.push(
                MenuItem::new(label, move |s: &mut Self, ctx| s.pick(ctx, &k)).help(
                    [
                        format!("Home in {place}. {count} {noun} here."),
                        TERMINAL_HINT.to_string(),
                    ]
                    .join(" "),
                ),
            );
        }
        items
    }
}

impl_state_for_menu!(HomeCityState);
