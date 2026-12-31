//! The new-career pickers: Alaska's own row in the home region list, and
//! one select sound for each pick (2.0 review, 2026-11-21).

use crate::states_main_menu_support::*;
use freight_fate::app::testing::TestApp;
use freight_fate::states::base::Key;
use freight_fate::states::main_menu::{
    CareerStartState, HomeCityState, HomeCountry, HomeCountryState, HomeTerminalState,
};

fn select_sounds(log: &freight_fate::app::testing::AudioLog) -> usize {
    log.borrow()
        .played
        .iter()
        .filter(|(key, _, _)| key == "ui/menu_select")
        .count()
}

#[test]
fn test_alaska_has_its_own_home_region_row() {
    let mut app = TestApp::new();
    let picker = HomeTerminalState::new(&app.ctx, "North", HomeCountry::UnitedStates);
    app.push_state(picker);
    let rows = labels::<HomeTerminalState>(&app);
    assert!(
        rows.iter().any(|row| row.starts_with("Alaska, ")),
        "{rows:#?}"
    );
    select::<HomeTerminalState>(&mut app, "Alaska");
    assert!(is::<HomeCityState>(&app));
    let cities = labels::<HomeCityState>(&app);
    assert!(
        cities.iter().any(|c| c.starts_with("Anchorage")),
        "{cities:#?}"
    );
    assert!(cities.iter().all(|c| c.ends_with("Alaska")), "{cities:#?}");

    // The Pacific Northwest keeps Washington and Oregon, without Alaska.
    key(&mut app, Key::Escape);
    select::<HomeTerminalState>(&mut app, "Pacific Northwest");
    let cities = labels::<HomeCityState>(&app);
    assert!(
        cities.iter().any(|c| c.starts_with("Seattle")),
        "{cities:#?}"
    );
    assert!(!cities.iter().any(|c| c.ends_with("Alaska")), "{cities:#?}");
}

#[test]
fn test_picking_a_home_city_and_a_carrier_plays_one_select_sound_each() {
    let mut app = TestApp::new();
    let picker = HomeTerminalState::new(&app.ctx, "One Click", HomeCountry::UnitedStates);
    app.push_state(picker);
    let log = app.record_audio();
    key(&mut app, Key::Return); // the default region
    assert!(is::<HomeCityState>(&app));
    assert_eq!(select_sounds(&log), 1, "region");
    key(&mut app, Key::Return); // the default city
    assert!(is::<CareerStartState>(&app));
    assert_eq!(select_sounds(&log), 2, "home city");
    key(&mut app, Key::Return); // the default carrier
    assert!(app.ctx.profile.is_some());
    assert_eq!(select_sounds(&log), 3, "carrier");
}

// -- Home country first, then one row per province or territory (Liam
// Erven's stream, 2026-12-20) ----------------------------------------------

fn help_of<S: freight_fate::states::base::Menu + 'static>(app: &TestApp) -> String {
    with_state::<S, _>(app, |s, ctx| {
        freight_fate::states::base::Menu::current_help(s, ctx)
    })
}

#[test]
fn test_home_country_lists_the_united_states_then_canada_with_counts() {
    let mut app = TestApp::new();
    let picker = HomeCountryState::new(&app.ctx, "Countries");
    assert_eq!(
        picker.countries(),
        vec![HomeCountry::UnitedStates, HomeCountry::Canada]
    );
    app.push_state(picker);
    let spoken = app.main_lines();
    assert!(
        spoken
            .iter()
            .any(|l| l == "Home country for your new career."),
        "{spoken:?}"
    );
    let rows = labels::<HomeCountryState>(&app);
    assert_eq!(rows.len(), 2, "{rows:?}");
    // The focus starts on the default city's country, Chicago's.
    assert!(current_label::<HomeCountryState>(&app).starts_with("United States, "));
    let us_regions = HomeTerminalState::new(&app.ctx, "Countries", HomeCountry::UnitedStates);
    let ca_rows = HomeTerminalState::new(&app.ctx, "Countries", HomeCountry::Canada);
    let us_n = labels_of(&mut app, us_regions);
    let ca_n = labels_of(&mut app, ca_rows);
    assert_eq!(rows[0], format!("United States, {} regions", us_n.len()));
    assert_eq!(
        rows[1],
        format!("Canada, {} provinces and territories", ca_n.len())
    );
    let territories = ca_n
        .iter()
        .filter(|r| {
            r.starts_with("Yukon, ")
                || r.starts_with("Northwest Territories, ")
                || r.starts_with("Nunavut, ")
        })
        .count();
    let provinces = ca_n.len() - territories;
    key(&mut app, Key::Down);
    let help = help_of::<HomeCountryState>(&app);
    let territory_words = if territories == 1 {
        "1 territory".to_string()
    } else {
        format!("{territories} territories")
    };
    assert_eq!(
        help,
        format!("Home cities in {provinces} provinces and {territory_words}.")
    );
}

fn labels_of(app: &mut TestApp, picker: HomeTerminalState) -> Vec<String> {
    app.push_state(picker);
    let rows = labels::<HomeTerminalState>(app);
    key(app, Key::Escape);
    rows
}

#[test]
fn test_no_canadian_city_under_the_united_states_and_no_us_city_under_canada() {
    let app = TestApp::new();
    let world = app.ctx.world;
    let us = HomeTerminalState::new(&app.ctx, "Split", HomeCountry::UnitedStates);
    let ca = HomeTerminalState::new(&app.ctx, "Split", HomeCountry::Canada);
    assert!(!us.offered_cities().is_empty());
    assert!(!ca.offered_cities().is_empty());
    for city in us.offered_cities() {
        assert!(
            !world.cities[&city].country.eq_ignore_ascii_case("CA"),
            "{city}"
        );
    }
    for city in ca.offered_cities() {
        assert!(
            world.cities[&city].country.eq_ignore_ascii_case("CA"),
            "{city}"
        );
    }
    let all = HomeCountryState::new(&app.ctx, "Split").offered_cities();
    assert_eq!(
        all.len(),
        us.offered_cities().len() + ca.offered_cities().len()
    );
}

#[test]
fn test_a_territory_row_says_territory_and_a_province_row_says_province() {
    let mut app = TestApp::new();
    let picker = HomeCountryState::new(&app.ctx, "Kinds");
    app.push_state(picker);
    select::<HomeCountryState>(&mut app, "Canada");
    assert!(is::<HomeTerminalState>(&app));
    assert!(
        app.main_lines()
            .iter()
            .any(|l| l == "Home province or territory for your new career."),
        "{:?}",
        app.main_lines()
    );
    let rows = labels::<HomeTerminalState>(&app);
    let help_for = |app: &mut TestApp, prefix: &str| -> String {
        key(app, Key::Home);
        for _ in 0..rows.len() {
            if current_label::<HomeTerminalState>(app).starts_with(prefix) {
                return help_of::<HomeTerminalState>(app);
            }
            key(app, Key::Down);
        }
        panic!("no {prefix} row: {rows:?}");
    };
    let yukon = help_for(&mut app, "Yukon, ");
    assert!(yukon.starts_with("Yukon, a territory. "), "{yukon}");
    assert!(!yukon.contains("the Yukon"), "{yukon}");
    let nwt = help_for(&mut app, "Northwest Territories, ");
    assert!(
        nwt.starts_with("The Northwest Territories, a territory. "),
        "{nwt}"
    );
    let alberta = help_for(&mut app, "Alberta, ");
    assert!(alberta.starts_with("Alberta, a province. "), "{alberta}");
    assert!(
        alberta.ends_with(" where a carrier is hiring."),
        "{alberta}"
    );
}

#[test]
fn test_calgary_is_its_own_row_and_its_help_keeps_the_province() {
    let mut app = TestApp::new();
    let picker = HomeTerminalState::new(&app.ctx, "Calgary", HomeCountry::Canada);
    app.push_state(picker);
    select::<HomeTerminalState>(&mut app, "Alberta");
    assert!(is::<HomeCityState>(&app));
    assert!(
        app.main_lines().iter().any(|l| l
            == "Alberta home cities. Your truck may start at a carrier terminal in another city."),
        "{:?}",
        app.main_lines()
    );
    let cities = labels::<HomeCityState>(&app);
    assert!(cities.iter().any(|c| c == "Calgary"), "{cities:?}");
    assert!(!cities.iter().any(|c| c.contains("Alberta")), "{cities:?}");
    select::<HomeCityState>(&mut app, "Calgary");
    // Selecting moved on to the carriers; step back and read the row's help.
    key(&mut app, Key::Escape);
    let help = help_of::<HomeCityState>(&app);
    assert!(help.starts_with("Home in Calgary, Alberta. "), "{help}");
}

#[test]
fn test_a_new_career_in_whitehorse_walks_country_territory_city_carrier() {
    let mut app = TestApp::new();
    let picker = HomeCountryState::new(&app.ctx, "North Start");
    app.push_state(picker);
    select::<HomeCountryState>(&mut app, "Canada");
    select::<HomeTerminalState>(&mut app, "Yukon");
    select::<HomeCityState>(&mut app, "Whitehorse");
    assert!(is::<CareerStartState>(&app));
    key(&mut app, Key::Return);
    let profile = app.ctx.profile.clone().expect("a career was created");
    assert_eq!(profile.home_city, "whitehorse_yt_ca");
}

#[test]
fn starting_a_job_out_of_town_keeps_the_picked_home() {
    let mut app = TestApp::new();
    let home = "atlantic_city_nj_us";
    let region = app.ctx.world.cities[home].region.clone();
    let picker = HomeCityState::new(&app.ctx, "Shore", &region, &[home.to_string()]);
    app.push_state(picker);
    assert!(help_of::<HomeCityState>(&app).contains("carrier terminal in another city"));
    select::<HomeCityState>(&mut app, "Atlantic City");
    assert!(app
        .main_lines()
        .iter()
        .any(|line| line.contains("Your home is Atlantic City, New Jersey.")));
    assert!(labels::<CareerStartState>(&app)
        .iter()
        .any(|line| line.contains("Truck starts at Androscoggin Freight Hartford terminal.")));
    app.clear_speech();
    select::<CareerStartState>(&mut app, "Androscoggin Freight");
    let lines = app.main_lines();
    assert!(
        lines.iter().any(|line| line
            .contains("Your home is Atlantic City. Your truck starts in Hartford, Connecticut.")),
        "{lines:?}"
    );
    let profile = app.ctx.profile.as_ref().unwrap();
    assert_eq!(profile.home_city, home);
    assert_eq!(profile.home_terminal_city, "hartford_ct_us");
    assert_eq!(profile.current_city, "hartford_ct_us");
}
