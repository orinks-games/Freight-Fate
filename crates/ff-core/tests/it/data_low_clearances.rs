//! No route passes under a structure lower than a legal truck, 13 ft 6 in,
//! except the legs listed as waiting for a re-route. A record that low
//! contradicts itself: the leg is a truck route, and the record says a
//! truck cannot pass. Either the record is wrong (the restrictions ledger
//! rejects it) or the route is (it is listed here until it is re-routed).

use crate::data_support::*;

const LEGAL_HEIGHT_FT: f64 = 13.5;
const BASELINE: &str = include_str!("data_low_clearance_reroutes.txt");

fn baseline() -> Vec<(String, f64, f64)> {
    BASELINE
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let mut parts = l.split_whitespace();
            let leg = parts.next().expect("leg").to_string();
            let at: f64 = parts.next().expect("mile").parse().expect("mile");
            let ft: f64 = parts.next().expect("feet").parse().expect("feet");
            (leg, at, ft)
        })
        .collect()
}

#[test]
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "reads the restrictions of every leg; run with cargo test-all"
)]
fn no_route_passes_under_a_structure_lower_than_a_truck_unless_listed() {
    let listed = baseline();
    let mut found = Vec::new();
    for leg in &world().legs {
        for r in leg.restrictions() {
            if r.kind == "low_clearance" && r.feet < LEGAL_HEIGHT_FT {
                found.push((format!("{}:{}", leg.a, leg.b), r.at_mi, r.feet));
            }
        }
    }
    let same = |a: &(String, f64, f64), b: &(String, f64, f64)| {
        a.0 == b.0 && (a.1 - b.1).abs() < 0.05 && (a.2 - b.2).abs() < 0.005
    };
    let new: Vec<_> = found
        .iter()
        .filter(|f| !listed.iter().any(|l| same(f, l)))
        .collect();
    assert!(
        new.is_empty(),
        "records under {LEGAL_HEIGHT_FT} ft not in the re-route list (check each against the \
         bridge inventory; reject a wrong one in the restrictions ledger): {new:#?}"
    );
    let gone: Vec<_> = listed
        .iter()
        .filter(|l| !found.iter().any(|f| same(f, l)))
        .collect();
    assert!(
        gone.is_empty(),
        "these listed legs no longer pass under a low structure; delete their lines from \
         data_low_clearance_reroutes.txt so the list only shrinks: {gone:#?}"
    );
}
