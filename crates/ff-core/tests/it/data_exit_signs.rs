//! Ontario exits that signed a bare number say what the sign says
//! (`data/world_source/corrections/exit_signs.jsonl`, read from each ramp's
//! own tags in the OpenStreetMap planet file of 2026-12-07; 2026-12-11).

use crate::sim_support::*;

/// What the game says for the exit numbered `exit_ref` on the stored leg
/// `a` to `b`, driven forward (A to B) or back.
fn phrase(a: &str, b: &str, exit_ref: &str, forward: bool) -> String {
    let leg = world()
        .legs
        .iter()
        .find(|l| l.a == a && l.b == b)
        .unwrap_or_else(|| panic!("no leg {a} to {b}"));
    leg.corridor()
        .interchanges
        .iter()
        .find(|ix| ix.exit_ref == exit_ref && ix.holds(forward))
        .unwrap_or_else(|| panic!("no exit {exit_ref} on {a} to {b}, forward={forward}"))
        .spoken_phrase()
}

#[test]
fn ontario_exits_say_the_street_on_the_sign() {
    // Toronto's 145 and 392 are signed on the westbound carriageway, so on
    // the stored Toronto to Oshawa leg they are the drive back's. I-81 joins
    // Highway 401 at exit 661, so the leg from Watertown passes no exit 661.
    for (a, b, exit_ref, forward, said) in [
        ("toronto_on_ca", "oshawa_on_ca", "145", false, "exit 145 for Lake Shore Boulevard"),
        ("toronto_on_ca", "oshawa_on_ca", "392", false, "exit 392 toward Sheppard Avenue and Port Union Road"),
        ("barrie_on_ca", "north_bay_on_ca", "189", true, "exit 189 for Muskoka Road 118 West toward Taylor Road and Bracebridge"),
        ("barrie_on_ca", "parry_sound_on_ca", "177", true, "exit 177 for Muskoka Road 38 toward Bala"),
        ("brockville_on_ca", "kingston_on_ca", "661", true, "exit 661 for Highway 137 and I-81 toward Hill Island, Ontario, and 1000 Islands Bridge"),
        ("hamilton_on_ca", "st_catharines_on_ca", "78", true, "exit 78 for Fifty Road"),
        ("mississauga_on_ca", "kitchener_on_ca", "342", true, "exit 342 for Hurontario Street"),
        ("hamilton_on_ca", "st_catharines_on_ca", "88", true, "exit 88 toward Centennial Parkway and South Service Road"),
        ("hamilton_on_ca", "woodstock_on_ca", "33", true, "exit 33 toward Paris Road South and Paris Road North"),
        ("pembroke_on_ca", "ottawa_on_ca", "142", true, "exit 142 toward Palladium Drive South and Palladium Drive North"),
        ("toronto_on_ca", "peterborough_on_ca", "26", true, "exit 26 toward Porter Road, Bethany, and Pontypool"),
        ("windsor_on_ca", "chatham_on_ca", "81", true, "exit 81 toward Bloomfield Road and Chatham"),
    ] {
        assert_eq!(phrase(a, b, exit_ref, forward), said, "{a} to {b}");
    }
}
