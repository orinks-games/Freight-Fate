//! Ontario exits that signed a bare number say what the sign says
//! (`data/world_source/corrections/exit_signs.jsonl`, read from each ramp's
//! own tags in the OpenStreetMap planet file of 2026-12-07; 2026-12-11).

use crate::sim_support::*;

/// What the game says for the exit numbered `exit_ref` on the stored leg
/// `a` to `b`.
fn phrase(a: &str, b: &str, exit_ref: &str) -> String {
    let leg = world()
        .legs
        .iter()
        .find(|l| l.a == a && l.b == b)
        .unwrap_or_else(|| panic!("no leg {a} to {b}"));
    leg.corridor()
        .interchanges
        .iter()
        .find(|ix| ix.exit_ref == exit_ref)
        .unwrap_or_else(|| panic!("no exit {exit_ref} on {a} to {b}"))
        .spoken_phrase()
}

#[test]
fn ontario_exits_say_the_street_on_the_sign() {
    for (a, b, exit_ref, said) in [
        ("toronto_on_ca", "oshawa_on_ca", "145", "exit 145 for Lake Shore Boulevard"),
        ("toronto_on_ca", "oshawa_on_ca", "392", "exit 392 toward Sheppard Avenue and Port Union Road"),
        ("barrie_on_ca", "north_bay_on_ca", "189", "exit 189 for Muskoka Road 118 West toward Taylor Road and Bracebridge"),
        ("barrie_on_ca", "parry_sound_on_ca", "177", "exit 177 for Muskoka Road 38 toward Bala"),
        ("brockville_on_ca", "kingston_on_ca", "661", "exit 661 for Highway 137 and I-81 toward Hill Island, Ontario, and 1000 Islands Bridge"),
        ("watertown_ny_us", "kingston_on_ca", "661", "exit 661 for Highway 137 and I-81 toward Hill Island, Ontario, and 1000 Islands Bridge"),
        ("hamilton_on_ca", "st_catharines_on_ca", "78", "exit 78 for Fifty Road"),
        ("mississauga_on_ca", "kitchener_on_ca", "342", "exit 342 for Hurontario Street"),
        ("hamilton_on_ca", "st_catharines_on_ca", "88", "exit 88 toward Centennial Parkway and South Service Road"),
        ("hamilton_on_ca", "woodstock_on_ca", "33", "exit 33 toward Paris Road South and Paris Road North"),
        ("pembroke_on_ca", "ottawa_on_ca", "142", "exit 142 toward Palladium Drive South and Palladium Drive North"),
        ("toronto_on_ca", "peterborough_on_ca", "26", "exit 26 toward Porter Road, Bethany, and Pontypool"),
        ("windsor_on_ca", "chatham_on_ca", "81", "exit 81 toward Bloomfield Road and Chatham"),
    ] {
        assert_eq!(phrase(a, b, exit_ref), said, "{a} to {b}");
    }
}
