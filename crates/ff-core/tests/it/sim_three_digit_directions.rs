//! The direction each three-digit Interstate leg says, against the way its
//! road is signed (brief 6 of the 2.0 finish, 2026-12-11).

use crate::sim_support::*;
use ff_core::sim::trip_route_helpers::leg_heading;

/// Every leg that rides a three-digit Interstate, both ways, says the
/// direction its road is signed. Each was read from OpenStreetMap's route
/// relation for the road in that state (planet file of 2026-12-07): I-270
/// in Maryland, I-380 in Iowa, I-390 and I-190 in New York, I-476 in
/// Pennsylvania, I-530 in Arkansas and I-680 and I-880 in California are
/// signed north and south though their numbers are even, and I-495 on Long
/// Island east and west though its number is odd (2026-12-11).
#[test]
fn test_three_digit_interstates_say_their_signed_direction() {
    let w = world();
    for (highway, from, to, forward, back) in [
        (
            "I-555",
            "jonesboro_ar_us",
            "memphis_tn_us",
            "South",
            "North",
        ),
        (
            "I-530",
            "little_rock_ar_us",
            "pine_bluff_ar_us",
            "South",
            "North",
        ),
        (
            "I-680",
            "fairfield_ca_us",
            "salinas_ca_us",
            "South",
            "North",
        ),
        (
            "I-680",
            "fairfield_ca_us",
            "san_jose_ca_us",
            "South",
            "North",
        ),
        (
            "I-215",
            "oceanside_ca_us",
            "victorville_ca_us",
            "North",
            "South",
        ),
        (
            "I-215",
            "riverside_ca_us",
            "oceanside_ca_us",
            "South",
            "North",
        ),
        ("I-210", "riverside_ca_us", "valencia_ca_us", "West", "East"),
        ("I-580", "san_jose_ca_us", "stockton_ca_us", "East", "West"),
        (
            "I-880",
            "santa_rosa_ca_us",
            "san_jose_ca_us",
            "South",
            "North",
        ),
        (
            "I-580",
            "stockton_ca_us",
            "san_francisco_ca_us",
            "West",
            "East",
        ),
        (
            "I-395",
            "new_london_ct_us",
            "worcester_ma_us",
            "North",
            "South",
        ),
        (
            "I-270",
            "washington_dc_us",
            "hagerstown_md_us",
            "North",
            "South",
        ),
        (
            "I-395",
            "washington_dc_us",
            "manassas_va_us",
            "South",
            "North",
        ),
        (
            "I-185",
            "lagrange_ga_us",
            "columbus_ga_us",
            "South",
            "North",
        ),
        (
            "I-380",
            "cedar_rapids_ia_us",
            "iowa_city_ia_us",
            "South",
            "North",
        ),
        (
            "I-380",
            "waterloo_ia_us",
            "cedar_rapids_ia_us",
            "South",
            "North",
        ),
        (
            "I-155",
            "peoria_il_us",
            "springfield_il_us",
            "South",
            "North",
        ),
        (
            "I-196",
            "south_bend_in_us",
            "grand_rapids_mi_us",
            "East",
            "West",
        ),
        ("I-135", "salina_ks_us", "wichita_ks_us", "South", "North"),
        ("I-335", "topeka_ks_us", "emporia_ks_us", "South", "North"),
        (
            "I-165",
            "owensboro_ky_us",
            "bowling_green_ky_us",
            "South",
            "North",
        ),
        ("I-195", "barnstable_ma_us", "newport_ri_us", "West", "East"),
        (
            "I-495",
            "worcester_ma_us",
            "portsmouth_nh_us",
            "North",
            "South",
        ),
        (
            "I-270",
            "hagerstown_md_us",
            "manassas_va_us",
            "South",
            "North",
        ),
        (
            "I-196",
            "grand_rapids_mi_us",
            "chicago_il_us",
            "West",
            "East",
        ),
        (
            "I-495",
            "manchester_nh_us",
            "worcester_ma_us",
            "South",
            "North",
        ),
        (
            "I-295",
            "carneys_point_nj_us",
            "wilmington_de_us",
            "South",
            "North",
        ),
        ("I-195", "toms_river_nj_us", "trenton_nj_us", "West", "East"),
        (
            "I-295",
            "trenton_nj_us",
            "carneys_point_nj_us",
            "South",
            "North",
        ),
        (
            "I-190 / Peace Bridge",
            "buffalo_ny_us",
            "fort_erie_on_ca",
            "North",
            "South",
        ),
        ("I-390", "elmira_ny_us", "rochester_ny_us", "North", "South"),
        ("I-495", "riverhead_ny_us", "new_york_ny_us", "West", "East"),
        (
            "I-390",
            "rochester_ny_us",
            "williamsport_pa_us",
            "South",
            "North",
        ),
        (
            "I-279",
            "cranberry_township_pa_us",
            "pittsburgh_pa_us",
            "South",
            "North",
        ),
        (
            "I-476",
            "philadelphia_pa_us",
            "allentown_pa_us",
            "North",
            "South",
        ),
        (
            "I-476",
            "scranton_pa_us",
            "allentown_pa_us",
            "South",
            "North",
        ),
        (
            "I-169",
            "clarksville_tn_us",
            "evansville_in_us",
            "North",
            "South",
        ),
        (
            "I-264",
            "norfolk_va_us",
            "virginia_beach_va_us",
            "East",
            "West",
        ),
        (
            "QEW / I-190",
            "fort_erie_on_ca",
            "buffalo_ny_us",
            "South",
            "North",
        ),
        (
            "Hwy 405 / I-190",
            "niagara_falls_on_ca",
            "buffalo_ny_us",
            "South",
            "North",
        ),
    ] {
        assert_eq!(
            leg_heading(w, highway, from, to),
            forward,
            "{highway} {from} to {to}"
        );
        assert_eq!(
            leg_heading(w, highway, to, from),
            back,
            "{highway} {to} to {from}"
        );
    }
}
