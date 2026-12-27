//! The county key (Alt+5) on Canadian miles: each province's own local
//! level by name, the province's missing-data line over an area kept
//! silent, and the "has no counties" line where there is no such level.
//! Every position is a real one on a real leg.

use ff_core::data::world::get_world;
use ff_core::models::jobs::{Job, CARGO_CATALOG};
use ff_core::models::profile::Profile;
use ff_core::sim::weather::WeatherKind;

use freight_fate::app::testing::TestApp;
use freight_fate::states::driving::DrivingState;
use freight_fate::states::driving_core::DRIVE_PHASE_DELIVERY;

/// What Alt+5 says `at_mi` miles into the one-leg drive from `from` to `to`.
fn county_line(from: &str, to: &str, at_mi: f64) -> String {
    let mut app = TestApp::new();
    let world = get_world();
    let mut profile = Profile::named_in("Counties", from);
    profile.tutorial_done = true;
    app.ctx.profile = Some(profile);
    let route = world
        .supported_route(from, to, None)
        .expect("the world routes")
        .expect("the drive has a route");
    assert_eq!(route.legs.len(), 1, "{from} to {to} is one leg");
    let mut job = Job::new(
        &CARGO_CATALOG["general"],
        12.0,
        from,
        "company yard",
        to,
        route.miles(),
        1000.0,
        12.0,
    );
    job.destination_location = "freight market".to_string();
    let mut d = DrivingState::new(
        &mut app.ctx,
        job,
        route,
        None,
        DRIVE_PHASE_DELIVERY,
        Some(12.0),
    );
    d.trip.set_npc_vehicles(Vec::new());
    d.trip.weather.current = WeatherKind::Clear;
    d.facility_streets_on = false;
    d.trip.position_mi = at_mi;
    app.clear_speech();
    d.speak_current_county(&mut app.ctx);
    app.main_lines().last().expect("a county line").clone()
}

#[test]
fn test_county_key_names_an_ontario_county() {
    // Highway 401: Hastings, then Lennox and Addington from mile 19.4.
    assert_eq!(
        county_line("belleville_on_ca", "kingston_on_ca", 30.0),
        "In Lennox and Addington County."
    );
}

#[test]
fn test_county_key_names_an_ontario_single_tier_city() {
    // Highway 401 east: Toronto until Durham Region at mile 27.6.
    assert_eq!(
        county_line("toronto_on_ca", "oshawa_on_ca", 10.0),
        "In the City of Toronto."
    );
}

#[test]
fn test_county_key_names_a_quebec_regional_county_municipality() {
    assert_eq!(
        county_line("drummondville_qc_ca", "montreal_qc_ca", 5.0),
        "In the Drummond Regional County Municipality."
    );
}

#[test]
fn test_county_key_names_a_quebec_city_in_its_own_territory() {
    // A-20 into the island: the city of Montréal, not the agglomeration.
    assert_eq!(
        county_line("drummondville_qc_ca", "montreal_qc_ca", 69.0),
        "In Montréal."
    );
}

#[test]
fn test_county_key_says_quebec_city_not_the_province_name() {
    // Quebec records its capital as plain "Québec", which a listener takes
    // for the province.
    assert_eq!(
        county_line("quebec_city_qc_ca", "saguenay_qc_ca", 3.0),
        "In Québec City."
    );
}

#[test]
fn test_county_key_names_a_british_columbia_regional_district_with_the() {
    assert_eq!(
        county_line("kamloops_bc_ca", "salmon_arm_bc_ca", 60.0),
        "In the Columbia Shuswap Regional District."
    );
}

#[test]
fn test_county_key_names_a_saskatchewan_rural_municipality() {
    // Highway 11: Corman Park No. 344, said without its number.
    assert_eq!(
        county_line("saskatoon_sk_ca", "regina_sk_ca", 10.0),
        "In the Rural Municipality of Corman Park."
    );
}

#[test]
fn test_county_key_names_a_prairie_village() {
    // Kenaston, a village, from mile 50.8 to 51.3 (director's ruling,
    // 2026-12-23: villages are municipalities and are named).
    assert_eq!(
        county_line("saskatoon_sk_ca", "regina_sk_ca", 51.0),
        "In the Village of Kenaston."
    );
    // Beiseker on Highway 9.
    assert_eq!(
        county_line("calgary_ab_ca", "hanna_ab_ca", 47.5),
        "In the Village of Beiseker."
    );
}

#[test]
fn test_county_key_says_a_reserve_has_no_municipality() {
    // Stoney 142, 143, 144 on Highway 1 west of Calgary: on record with no
    // municipality, which is not a gap in the data.
    assert_eq!(
        county_line("calgary_ab_ca", "golden_bc_ca", 40.0),
        "No municipality here."
    );
    // Pessamit on Route 138.
    assert_eq!(
        county_line("baie_comeau_qc_ca", "saguenay_qc_ca", 30.0),
        "No regional county municipality here."
    );
}

#[test]
fn test_county_key_names_the_eeyou_istchee_james_bay_territory() {
    assert_eq!(
        county_line("chibougamau_qc_ca", "val_d_or_qc_ca", 90.0),
        "In the Eeyou Istchee James Bay Territory."
    );
}

#[test]
fn test_county_key_spells_the_number_and_drops_brackets() {
    assert_eq!(
        county_line("hanna_ab_ca", "calgary_ab_ca", 4.0),
        "In Special Area Number 2."
    );
    // The census splits the Rural Municipality of Mountain in two.
    assert_eq!(
        county_line("dauphin_mb_ca", "swan_river_mb_ca", 60.0),
        "In the Rural Municipality of Mountain."
    );
}

#[test]
fn test_county_key_names_a_local_government_district_and_senneville() {
    assert_eq!(
        county_line("thompson_mb_ca", "grand_rapids_mb_ca", 10.0),
        "In the Local Government District of Mystery Lake."
    );
    assert_eq!(
        county_line("montreal_qc_ca", "ottawa_on_ca", 23.5),
        "In Senneville."
    );
}

#[test]
fn test_county_key_names_an_alberta_county() {
    assert_eq!(
        county_line("brooks_ab_ca", "calgary_ab_ca", 50.0),
        "In Wheatland County."
    );
}

#[test]
fn test_county_key_names_a_manitoba_rural_municipality() {
    assert_eq!(
        county_line("regina_sk_ca", "brandon_mb_ca", 190.0),
        "In the Rural Municipality of Sifton."
    );
}

#[test]
fn test_county_key_names_a_new_brunswick_county() {
    assert_eq!(
        county_line("moncton_nb_ca", "fredericton_nb_ca", 60.0),
        "In Queens County."
    );
}

#[test]
fn test_county_key_names_a_nova_scotia_county() {
    assert_eq!(
        county_line("halifax_ns_ca", "truro_ns_ca", 35.0),
        "In Hants County."
    );
}

#[test]
fn test_county_key_names_a_prince_edward_island_county() {
    assert_eq!(
        county_line("charlottetown_pe_ca", "summerside_pe_ca", 30.0),
        "In Prince County."
    );
}

#[test]
fn test_county_key_says_yukon_has_none() {
    assert_eq!(
        county_line("whitehorse_yt_ca", "carmacks_yt_ca", 50.0),
        "Yukon has no counties."
    );
}

#[test]
fn test_county_key_says_the_northwest_territories_have_none() {
    assert_eq!(
        county_line("fort_providence_nt_ca", "yellowknife_nt_ca", 50.0),
        "The Northwest Territories have no counties."
    );
}

#[test]
fn test_county_key_says_newfoundland_has_none() {
    assert_eq!(
        county_line("st_johns_nl_ca", "clarenville_nl_ca", 50.0),
        "Newfoundland and Labrador has no counties."
    );
}

/// Highway 1 across the Alberta line at mile 45.1, both ways: neither side
/// borrows the other province's area.
#[test]
fn test_county_key_stops_at_the_alberta_line_in_both_directions() {
    let (bc, ab) = (
        "In the Columbia Shuswap Regional District.",
        "In Improvement District Number 9, Banff.",
    );
    assert_eq!(county_line("golden_bc_ca", "calgary_ab_ca", 44.0), bc);
    assert_eq!(county_line("golden_bc_ca", "calgary_ab_ca", 46.0), ab);
    assert_eq!(county_line("calgary_ab_ca", "golden_bc_ca", 119.0), ab);
    assert_eq!(county_line("calgary_ab_ca", "golden_bc_ca", 121.0), bc);
    assert_eq!(
        county_line("calgary_ab_ca", "golden_bc_ca", 5.0),
        "In the City of Calgary."
    );
}

/// The Pacific Highway crossing at Blaine, both ways.
#[test]
fn test_county_key_names_each_side_of_the_border_at_blaine() {
    assert_eq!(
        county_line("blaine_wa_us", "surrey_bc_ca", 0.5),
        "In Whatcom County."
    );
    assert_eq!(
        county_line("blaine_wa_us", "surrey_bc_ca", 5.0),
        "In the Metro Vancouver Regional District."
    );
    assert_eq!(
        county_line("surrey_bc_ca", "blaine_wa_us", 5.0),
        "In the Metro Vancouver Regional District."
    );
    assert_eq!(
        county_line("surrey_bc_ca", "blaine_wa_us", 13.5),
        "In Whatcom County."
    );
}
