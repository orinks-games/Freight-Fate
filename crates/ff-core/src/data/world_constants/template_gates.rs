//! Geography gates for template facilities (the two large city-key sets of
//! `freight_fate/data/world_constants.py`, split out only to keep the parent
//! file under the size ceiling).

use std::collections::HashSet;

use once_cell::sync::Lazy;

use super::stand_in_markets::STAND_IN_MARKET_CITY_KEYS;

// Geography gates for template facilities. Market tags apply per region or
// state, which over-stamps water- and rail-dependent facility types onto
// cities that plainly lack them (a port terminal in landlocked Lampasas).
// The tags themselves stay untouched -- they also drive cargo-weight
// bonuses -- only the stamped facility is gated here.
//
// Cities that plausibly host a working port terminal: deep-water coastal,
// Great Lakes, or navigable-river barge ports per MARAD/USACE port and
// waterway profiles. A template port_terminal is only stamped in these.
pub const TEMPLATE_PORT_TERMINAL_CITY_KEYS: &[&str] = &[
    "albany_ny_us",
    "alexandria_la_us",
    "astoria_or_us",
    "baltimore_md_us",
    "baton_rouge_la_us",
    "beaumont_tx_us",
    "boston_ma_us",
    "bridgeport_ct_us",
    "brownsville_tx_us",
    "brunswick_ga_us",
    "buffalo_ny_us",
    "cape_charles_va_us",
    "charleston_sc_us",
    "chicago_il_us",
    "cleveland_oh_us",
    "coos_bay_or_us",
    "corpus_christi_tx_us",
    "detroit_mi_us",
    "duluth_mn_us",
    "erie_pa_us",
    "escanaba_mi_us",
    "eureka_ca_us",
    "everett_wa_us",
    "gary_in_us",
    "green_bay_wi_us",
    "gulfport_ms_us",
    "houma_la_us",
    "houston_tx_us",
    "jacksonville_fl_us",
    "lafayette_la_us",
    "lake_charles_la_us",
    "little_rock_ar_us",
    "longview_wa_us",
    "los_angeles_ca_us",
    "marquette_mi_us",
    "memphis_tn_us",
    "miami_fl_us",
    "milwaukee_wi_us",
    "mobile_al_us",
    "monroe_la_us",
    "muskegon_mi_us",
    "natchitoches_la_us",
    "new_haven_ct_us",
    "new_london_ct_us",
    "new_orleans_la_us",
    "new_york_ny_us",
    "newark_nj_us",
    "newport_or_us",
    "norfolk_va_us",
    "olympia_wa_us",
    "orange_tx_us",
    "oxnard_ca_us",
    "panama_city_fl_us",
    "pensacola_fl_us",
    "philadelphia_pa_us",
    "port_angeles_wa_us",
    "portland_me_us",
    "portland_or_us",
    "portsmouth_nh_us",
    "providence_ri_us",
    "richmond_va_us",
    "sacramento_ca_us",
    "salisbury_md_us",
    "san_diego_ca_us",
    "san_francisco_ca_us",
    "sault_ste_marie_mi_us",
    "savannah_ga_us",
    "seattle_wa_us",
    "shreveport_la_us",
    "st_louis_mo_us",
    "stockton_ca_us",
    "sulphur_la_us",
    "tampa_fl_us",
    "the_dalles_or_us",
    "toledo_oh_us",
    "tri_cities_wa_us",
    "tulsa_ok_us",
    "victoria_tx_us",
    "west_palm_beach_fl_us",
    "wilmington_de_us",
    "wilmington_nc_us",
    "winona_mn_us",
];

// Cities with no rail intermodal service within practical dray reach: the
// template intermodal_ramp is suppressed here (curated rail facilities are
// never affected). Sourced from the class-I railroads' published terminal
// networks; uncertain cases keep their ramp. Newfoundland's towns have had
// no railway since 1988.
pub const TEMPLATE_INTERMODAL_RAMP_DENYLIST_CITY_KEYS: &[&str] = &[
    "aberdeen_sd_us",
    "abilene_tx_us",
    "ada_ok_us",
    "alamosa_co_us",
    "albany_or_us",
    "albert_lea_mn_us",
    "altus_ok_us",
    "ames_ia_us",
    "anderson_in_us",
    "argentia_nl_ca",
    "astoria_or_us",
    "atlantic_city_nj_us",
    "atoka_ok_us",
    "austin_nv_us",
    "baker_city_or_us",
    "bangor_me_us",
    "barnstable_ma_us",
    "bartlesville_ok_us",
    "battle_mountain_nv_us",
    "bemidji_mn_us",
    "bend_or_us",
    "big_spring_tx_us",
    "bishop_ca_us",
    "bismarck_nd_us",
    "bloomington_in_us",
    "blythe_ca_us",
    "boise_city_ok_us",
    "boise_id_us",
    "bozeman_mt_us",
    "brookings_sd_us",
    "brownwood_tx_us",
    "buffalo_wy_us",
    "burlington_co_us",
    "burlington_ia_us",
    "burlington_vt_us",
    "butte_mt_us",
    "cape_girardeau_mo_us",
    "carson_city_nv_us",
    "casper_wy_us",
    "cedar_city_ut_us",
    "childress_tx_us",
    "chillicothe_oh_us",
    "chippewa_falls_wi_us",
    "clarendon_tx_us",
    "clarenville_nl_ca",
    "coffeyville_ks_us",
    "colby_ks_us",
    "columbia_mo_us",
    "columbus_in_us",
    "columbus_ne_us",
    "coos_bay_or_us",
    "corner_brook_nl_ca",
    "corvallis_or_us",
    "crescent_city_ca_us",
    "deer_lake_nl_ca",
    "delta_co_us",
    "devils_lake_nd_us",
    "dickinson_nd_us",
    "dodge_city_ks_us",
    "dover_de_us",
    "dubuque_ia_us",
    "dumas_tx_us",
    "durango_co_us",
    "durant_ok_us",
    "eau_claire_wi_us",
    "edwards_co_us",
    "effingham_il_us",
    "el_centro_ca_us",
    "elko_nv_us",
    "ely_nv_us",
    "emporia_ks_us",
    "enid_ok_us",
    "escanaba_mi_us",
    "eureka_ca_us",
    "eureka_nv_us",
    "fallon_nv_us",
    "fernley_nv_us",
    "findlay_oh_us",
    "fond_du_lac_wi_us",
    "fort_dodge_ia_us",
    "fortuna_ca_us",
    "galesburg_il_us",
    "gander_nl_ca",
    "garden_city_ks_us",
    "gillette_wy_us",
    "glasgow_mt_us",
    "glendive_mt_us",
    "glenwood_springs_co_us",
    "grand_falls_windsor_nl_ca",
    "grand_forks_nd_us",
    "grand_island_ne_us",
    "grand_rapids_mn_us",
    "grants_pass_or_us",
    "great_bend_ks_us",
    "great_falls_mt_us",
    "green_bay_wi_us",
    "green_river_ut_us",
    "havre_mt_us",
    "hays_ks_us",
    "helena_mt_us",
    "henryetta_ok_us",
    "hereford_tx_us",
    "hibbing_mn_us",
    "hot_springs_sd_us",
    "houghton_mi_us",
    "hutchinson_ks_us",
    "idaho_falls_id_us",
    "iron_mountain_mi_us",
    "jacksboro_tx_us",
    "jamestown_nd_us",
    "jamestown_ny_us",
    "joplin_mo_us",
    "junction_city_ks_us",
    "kalispell_mt_us",
    "kearney_ne_us",
    "keene_nh_us",
    "kellogg_id_us",
    "kenai_ak_us",
    "killeen_tx_us",
    "kirksville_mo_us",
    "klamath_falls_or_us",
    "kokomo_in_us",
    "la_crosse_wi_us",
    "la_grande_or_us",
    "lamar_co_us",
    "lampasas_tx_us",
    "laramie_wy_us",
    "lawton_ok_us",
    "lewiston_id_us",
    "lexington_ne_us",
    "libby_mt_us",
    "liberal_ks_us",
    "lima_oh_us",
    "limon_co_us",
    "logan_ut_us",
    "lone_pine_ca_us",
    "lufkin_tx_us",
    "lusk_wy_us",
    "mammoth_lakes_ca_us",
    "manassas_va_us",
    "mankato_mn_us",
    "mansfield_oh_us",
    "marion_oh_us",
    "marquette_mi_us",
    "marshalltown_ia_us",
    "mason_city_ia_us",
    "mattoon_il_us",
    "mcalester_ok_us",
    "mccall_id_us",
    "mcminnville_or_us",
    "medford_or_us",
    "midland_tx_us",
    "miles_city_mt_us",
    "mineral_wells_tx_us",
    "minot_nd_us",
    "mitchell_sd_us",
    "moab_ut_us",
    "monroe_la_us",
    "montpelier_vt_us",
    "montrose_co_us",
    "moses_lake_wa_us",
    "mount_shasta_ca_us",
    "mount_vernon_il_us",
    "muncie_in_us",
    "muskogee_ok_us",
    "nephi_ut_us",
    "newberg_or_us",
    "newport_or_us",
    "newport_ri_us",
    "norfolk_ne_us",
    "odessa_tx_us",
    "ogallala_ne_us",
    "okmulgee_ok_us",
    "ontario_or_us",
    "oshkosh_wi_us",
    "ottumwa_ia_us",
    "owatonna_mn_us",
    "pagosa_springs_co_us",
    "palestine_tx_us",
    "pampa_tx_us",
    "paris_tx_us",
    "pendleton_or_us",
    "pierre_sd_us",
    "plainview_tx_us",
    "pocatello_id_us",
    "ponca_city_ok_us",
    "poplar_bluff_mo_us",
    "port_angeles_wa_us",
    "port_aux_basques_nl_ca",
    "quincy_il_us",
    "rapid_city_sd_us",
    "rawlins_wy_us",
    "rice_lake_wi_us",
    "richfield_ut_us",
    "richmond_in_us",
    "ridgecrest_ca_us",
    "rochester_mn_us",
    "rock_springs_wy_us",
    "rolla_mo_us",
    "roseburg_or_us",
    "rutland_vt_us",
    "saint_george_ut_us",
    "saint_joseph_mo_us",
    "salina_ks_us",
    "salisbury_md_us",
    "san_angelo_tx_us",
    "sandpoint_id_us",
    "sault_ste_marie_mi_us",
    "scottsbluff_ne_us",
    "sedalia_mo_us",
    "sheboygan_wi_us",
    "sheridan_wy_us",
    "sidney_ne_us",
    "silverthorne_co_us",
    "sioux_city_ia_us",
    "sioux_falls_sd_us",
    "spearfish_sd_us",
    "st_johns_nl_ca",
    "state_college_pa_us",
    "stephenville_tx_us",
    "stillwater_ok_us",
    "stratford_tx_us",
    "superior_mt_us",
    "susanville_ca_us",
    "the_dalles_or_us",
    "toms_river_nj_us",
    "tonopah_nv_us",
    "traverse_city_mi_us",
    "trinidad_co_us",
    "twin_falls_id_us",
    "ukiah_ca_us",
    "utica_ny_us",
    "valdez_ak_us",
    "vernon_tx_us",
    "vincennes_in_us",
    "vineland_nj_us",
    "walla_walla_wa_us",
    "walsenburg_co_us",
    "waterloo_ia_us",
    "watertown_ny_us",
    "watertown_sd_us",
    "wausau_wi_us",
    "wells_nv_us",
    "wenatchee_wa_us",
    "west_wendover_nv_us",
    "wheatland_wy_us",
    "wichita_falls_tx_us",
    "wichita_ks_us",
    "williamsport_pa_us",
    "williston_nd_us",
    "willits_ca_us",
    "winnemucca_nv_us",
    "winona_mn_us",
    "wolf_point_mt_us",
    "woodburn_or_us",
    "yakima_wa_us",
    "yreka_ca_us",
];

static PORT_TERMINAL_CITIES: Lazy<HashSet<&'static str>> =
    Lazy::new(|| TEMPLATE_PORT_TERMINAL_CITY_KEYS.iter().copied().collect());
static INTERMODAL_RAMP_DENYLIST: Lazy<HashSet<&'static str>> = Lazy::new(|| {
    TEMPLATE_INTERMODAL_RAMP_DENYLIST_CITY_KEYS
        .iter()
        .copied()
        .collect()
});

/// A geography gate for a template facility type: `(allowlist, denylist)`.
#[derive(Clone, Copy)]
pub struct TemplateCityGate {
    pub allowlist: Option<&'static HashSet<&'static str>>,
    pub denylist: Option<&'static HashSet<&'static str>>,
}

/// type -> (allowlist or None, denylist or None); applied when stamping
/// template facilities in `expand_market_locations`.
/// The one facility type a stand-in market is stamped with.
///
/// A company yard ships general, retail and parcel freight and takes bulk
/// fuel, so a town with nothing surveyed is still somewhere a load can come
/// from or go to -- it just stops claiming to hold a warehouse, a cross-dock
/// and a grocery distribution centre as well.
pub const STAND_IN_MARKET_FACILITY_TYPE: &str = "company_yard";

/// Markets whose freight is curated complete: every real freight site in the
/// city is authored by hand, so no template facility is stamped there. A
/// generic grain elevator, intermodal ramp or warehouse in one of these towns
/// would be a business the map cannot back (Fairbanks job-board pins; the
/// Kenai, Seward and Valdez freight endpoints). A Canadian town opened to
/// loads across the border is listed too: it carries only the real sites a
/// corridor thread authored for it, never a stamped warehouse (brief 7,
/// 2026-11-22; Surrey is curated for the port, not complete).
pub const CURATED_COMPLETE_MARKET_CITY_KEYS: &[&str] = &[
    // Anchorage and Deadhorse carry the real Port of Alaska, carrier and
    // receiver sites read for them (Alaska freight brief, 2026-11-25), and
    // no stamped warehouse beside them.
    "anchorage_ak_us",
    "deadhorse_ak_us",
    "fairbanks_ak_us",
    "fort_knox_ak_us",
    // Haines carries its fuel stop and the Haines Packing plant (brief B,
    // 2026-11-30), no stamped yard.
    "haines_ak_us",
    "kenai_ak_us",
    "nikiski_ak_us",
    "north_pole_ak_us",
    "port_mackenzie_ak_us",
    "seward_ak_us",
    "skagway_ak_us",
    "valdez_ak_us",
    // Juneau and Ketchikan carry their fuel stop, stores and seafood plants
    // (Brief D, 2026-12-03), and Ketchikan its lumber yard; no stamped site.
    "juneau_ak_us",
    "ketchikan_ak_us",
    "surrey_bc_ca",
    "prince_george_bc_ca",
    "dawson_creek_bc_ca",
    "fort_st_john_bc_ca",
    "fort_nelson_bc_ca",
    "watson_lake_yt_ca",
    "whitehorse_yt_ca",
    "thompson_mb_ca",
    "baie_comeau_qc_ca",
    "sept_iles_qc_ca",
    // Northern Ontario and Manitoba roads (2026-12-09): International Falls
    // (the PCA mill and Menards), The Pas (the Manitoulin terminal and a
    // building supply) and Flin Flon (the Co-op food store).
    "international_falls_mn_us",
    "the_pas_mb_ca",
    "flin_flon_mb_ca",
    // The north, west half (corridor 5, 2026-11-22): towns with named sites.
    "fort_mcmurray_ab_ca",
    "peace_river_ab_ca",
    "high_level_ab_ca",
    "hay_river_nt_ca",
    "yellowknife_nt_ca",
    "smithers_bc_ca",
    "terrace_bc_ca",
    "kitimat_bc_ca",
    "prince_rupert_bc_ca",
    "dawson_city_yt_ca",
    // South Jersey (missing roads brief 1, 2026-11-22): each carries only the
    // sites authored for it, the Chambers Works and two distribution centres
    // at Carneys Point and the Cape May fishing docks.
    "carneys_point_nj_us",
    "cape_may_nj_us",
    // Florida and Georgia (missing roads, 2026-11-22): the port's cargo,
    // fuel, cement and salt terminals, and Gainesville's tractor plant,
    // poultry plant and freezer warehouse. Sebring and Crystal River keep
    // the template market.
    "port_canaveral_fl_us",
    "gainesville_ga_us",
    // Great Lakes (missing roads, 2026-11-22): the Joliet intermodal yards,
    // the Alpena cement plant, Pinney Dock at Ashtabula and Sandusky's
    // plants, each surveyed.
    "joliet_il_us",
    "alpena_mi_us",
    "ashtabula_oh_us",
    "sandusky_oh_us",
    // Northeast (missing roads, 2026-11-23): each new town keeps the plants,
    // warehouses and stores read from the map for it. Ithaca and Lexington
    // Park show only stores on the map, so freight is delivered there and
    // none starts there.
    "newburgh_ny_us",
    "lancaster_pa_us",
    "reading_pa_us",
    "gloucester_ma_us",
    "dubois_pa_us",
    "elmira_ny_us",
    "hanover_pa_us",
    "johnstown_pa_us",
    "pittsfield_ma_us",
    "riverhead_ny_us",
    "cranberry_township_pa_us",
    "ithaca_ny_us",
    "lexington_park_md_us",
    // South Central (missing roads, 2026-11-23): Sikeston keeps the
    // warehouse, plant and store read from the map for it.
    "sikeston_mo_us",
    // Alabama, Mississippi and South Carolina (missing roads, 2026-11-23):
    // the Pascagoula refinery, shipyard and fish plant, and Beaufort's
    // stores and its Commerce Park distribution centre, each surveyed.
    "pascagoula_ms_us",
    "beaufort_sc_us",
    // Texas and Louisiana (missing roads brief 3, 2026-11-23): the Denton
    // truck plant and mall, the Galveston, Freeport, Point Comfort, Port
    // Fourchon and Venice port sites, each with a store that takes dry freight.
    "denton_tx_us",
    "galveston_tx_us",
    "freeport_tx_us",
    "point_comfort_tx_us",
    "port_fourchon_la_us",
    "venice_la_us",
    // Appalachia and Mid-South (missing roads, 2026-11-23): each new town
    // keeps the port, plants and stores read from the map for it.
    "morehead_city_nc_us",
    "pinehurst_nc_us",
    "reedville_va_us",
    // Mountain and Northwest (missing roads, 2026-11-23): the Port of Grays
    // Harbor's Terminal 4 and AGP's export terminal, the Sierra Pacific
    // sawmill, a shopping centre and a Westport cold store, each surveyed.
    "aberdeen_wa_us",
    // Forks and Port Angeles (Liam Erven stream feedback, 2026-12-22): the
    // Riverside sawmill and a grocery in Forks; Interfor's sawmill, the Port's
    // Terminal 3 and log yard, a Safeway and a Walmart in Port Angeles, each
    // surveyed.
    "forks_wa_us",
    "port_angeles_wa_us",
    // Vancouver Island by ferry (map roadmap brief 12, 2026-12-09): Deltaport
    // and a Lineage cold store at Delta, the Harmac pulp mill and the Duke
    // Point sawmill at Nanaimo, and the Port Alberni paper mill.
    "delta_bc_ca",
    "nanaimo_bc_ca",
    "port_alberni_bc_ca",
    // Newfoundland (brief 11, 2026-12-09): St. John's keeps the Oceanex
    // terminal, Saputo's Mount Pearl distribution centre and a store; Corner
    // Brook its paper mill, port and a store. The other island towns keep
    // the template market beside what was read for them.
    "st_johns_nl_ca",
    "corner_brook_nl_ca",
];

/// Whether this city keeps only its authored freight locations. See
/// [`CURATED_COMPLETE_MARKET_CITY_KEYS`].
pub fn is_curated_complete_market(city_key: &str) -> bool {
    CURATED_COMPLETE_MARKET_CITY_KEYS.contains(&city_key)
}

/// Whether this city's freight market is a stand-in: nothing behind any of
/// its facilities was surveyed. See [`STAND_IN_MARKET_CITY_KEYS`].
pub fn is_stand_in_market(city_key: &str) -> bool {
    static KEYS: Lazy<HashSet<&'static str>> =
        Lazy::new(|| STAND_IN_MARKET_CITY_KEYS.iter().copied().collect());
    KEYS.contains(city_key)
}

pub fn template_facility_city_gate(facility_type: &str) -> Option<TemplateCityGate> {
    match facility_type {
        "port_terminal" => Some(TemplateCityGate {
            allowlist: Some(&PORT_TERMINAL_CITIES),
            denylist: None,
        }),
        "intermodal_ramp" => Some(TemplateCityGate {
            allowlist: None,
            denylist: Some(&INTERMODAL_RAMP_DENYLIST),
        }),
        _ => None,
    }
}
