//! Exits are read per carriageway (2026-12-24): a record signed for one way
//! of travel plays only that way. Nothing a driver relies on may be lost to
//! the split: a road stop still finds its exit each way it can be reached,
//! and an exit's ramp facts sit on the record for the way that ramp serves.

use ff_core::data::pavement::Ways;
use ff_core::data::world::get_world;
use ff_core::sim::trip_route_helpers::{served_interchange, served_this_way};

#[test]
fn test_every_stop_finds_its_exit_each_way_it_serves() {
    let world = get_world();
    let mut checked = 0;
    let mut lost = Vec::new();
    let mut other_side = Vec::new();
    for leg in &world.legs {
        for stop in &leg.stops {
            if stop.interchange_mi.is_none() {
                continue;
            }
            for forward in [true, false] {
                if !stop.applies_to_direction(forward) {
                    continue;
                }
                checked += 1;
                let at = || {
                    format!(
                        "{} to {} {}: {} at mile {}",
                        leg.a,
                        leg.b,
                        if forward { "forward" } else { "reverse" },
                        stop.name,
                        stop.at_mi
                    )
                };
                if served_interchange(leg, stop, forward).is_none() {
                    lost.push(at());
                } else if !served_this_way(leg, stop, forward) {
                    other_side.push(at());
                }
            }
        }
    }
    assert!(
        checked > 1000,
        "only {checked} stop directions carry an exit"
    );
    assert!(
        lost.is_empty(),
        "{} stops lost their exit:\n{}",
        lost.len(),
        lost.join("\n")
    );
    // A stop whose exit this way was not read (the leg starts at that
    // interchange, or the spacing kept a neighbour) answers from the other
    // carriageway's record. Measured 2026-12-24 on the 2026-12-14 read:
    // 113 of 1,918 stop directions.
    assert!(
        other_side.len() <= OTHER_SIDE_CEILING,
        "{} of {checked} stop directions answer from the other carriageway:\n{}",
        other_side.len(),
        other_side.join("\n")
    );
}

const OTHER_SIDE_CEILING: usize = 120;

#[test]
fn test_a_directed_exit_carries_only_its_own_ways_ramp_facts() {
    let world = get_world();
    let mut wrong = Vec::new();
    for leg in &world.legs {
        for ix in leg.interchanges() {
            let other_side = match ix.ways {
                Ways::Both => continue,
                Ways::Forward => (
                    ix.ramp_length_ft_backward,
                    ix.ramp_advisory_mph_backward,
                    ix.ramp_terminal_node_backward.map(|n| n as f64),
                ),
                Ways::Reverse => (
                    ix.ramp_length_ft_forward,
                    ix.ramp_advisory_mph_forward,
                    ix.ramp_terminal_node_forward.map(|n| n as f64),
                ),
            };
            if other_side != (None, None, None) {
                wrong.push(format!(
                    "{} to {} exit {} at {}",
                    leg.a, leg.b, ix.exit_ref, ix.at_mi
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} exits carry the other carriageway's ramp:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn test_each_way_keeps_its_ramp_facts() {
    // Of the numbered exits a driver passes each way, the share whose ramp
    // has a measured length for that way. Measured 2026-12-24 on the
    // 2026-12-14 planet read: 97.7% forward, 98.1% back (91.4% and 90.4%
    // before the carriageways were read apart). The floor sits a little
    // under it, so a read that drops ramps for one way fails here.
    let world = get_world();
    for forward in [true, false] {
        let (mut exits, mut measured) = (0usize, 0usize);
        for leg in &world.legs {
            for ix in leg.interchanges_toward(forward) {
                if ix.exit_ref.is_empty() {
                    continue;
                }
                exits += 1;
                let length = if forward {
                    ix.ramp_length_ft_forward
                } else {
                    ix.ramp_length_ft_backward
                };
                measured += usize::from(length.is_some());
            }
        }
        let share = measured as f64 / exits as f64;
        assert!(
            exits > 20_000,
            "forward={forward}: only {exits} numbered exits"
        );
        assert!(
            share >= RAMP_LENGTH_FLOOR,
            "forward={forward}: {measured} of {exits} exits have a ramp length ({share:.3})"
        );
    }
}

const RAMP_LENGTH_FLOOR: f64 = 0.95;

/// The exits signed `exit_ref` that a driver passes on the stored leg `a`
/// to `b`, driven forward (A to B) or back, as (via, places).
fn signs(a: &str, b: &str, exit_ref: &str, forward: bool) -> Vec<(String, Vec<String>)> {
    let world = get_world();
    let leg = world
        .legs
        .iter()
        .find(|l| l.a == a && l.b == b)
        .unwrap_or_else(|| panic!("no leg {a} to {b}"));
    leg.interchanges_toward(forward)
        .filter(|ix| ix.exit_ref == exit_ref)
        .map(|ix| (ix.via.clone(), ix.destinations.clone()))
        .collect()
}

fn one(via: &str, places: &[&str]) -> Vec<(String, Vec<String>)> {
    vec![(
        via.to_string(),
        places.iter().map(|p| p.to_string()).collect(),
    )]
}

/// Brief B2's exits whose sign came from the other carriageway, and the
/// wording each way's own ramp carries (OpenStreetMap planet 2026-12-14,
/// and the agency list where B2 found one).
#[test]
fn test_each_way_reads_its_own_ramps_sign() {
    // I-84 exit 2 in Portland: 43rd Avenue westbound, César E. Chávez
    // Boulevard eastbound, as each ramp is tagged (B2 extra case).
    let (a, b) = ("portland_or_us", "the_dalles_or_us");
    assert_eq!(
        signs(a, b, "2", true),
        one("", &["César E. Chávez Boulevard"])
    );
    assert_eq!(signs(a, b, "2", false), one("", &["43rd Avenue"]));
    // Eastbound to the George Washington Bridge passes exit 72; 72B is
    // westbound only (NJDOT, 2021-05-04).
    let (a, b) = ("allentown_pa_us", "new_york_ny_us");
    assert_eq!(
        signs(a, b, "72", true),
        one("US 9W", &["Palisades Parkway", "Fort Lee"])
    );
    assert!(signs(a, b, "72B", true).is_empty());
    // I-93 southbound has exit 43; 43A and 43B are northbound (MassDOT).
    let (a, b) = ("manchester_nh_us", "boston_ma_us");
    assert_eq!(
        signs(a, b, "43", true),
        one("MA 110;MA 113", &["Lawrence", "Dracut"])
    );
    assert!(signs(a, b, "43B", true).is_empty());
    // A-20 westbound at Dorval is 56-E for A-520 East and Avenue Dorval.
    let (a, b) = ("montreal_qc_ca", "cornwall_on_ca");
    assert_eq!(
        signs(a, b, "56-E", true),
        one("A-520 East", &["Avenue Dorval", "Pierre-Elliott-Trudeau"])
    );
    // 134B and 134A on I-65 are northbound only.
    assert!(signs("indianapolis_in_us", "nashville_tn_us", "134B", true).is_empty());
}

#[test]
fn test_a_junction_off_the_legs_road_is_no_exit_of_it() {
    // CT 15's exit 64A beside I-91 at Meriden (B2 extra case).
    for forward in [true, false] {
        assert!(signs("new_haven_ct_us", "hartford_ct_us", "64A", forward).is_empty());
    }
    // I-35W's 9B junction joins two motorway ways and has no ramp of its
    // own. Its wording once came from I-494's ramps; a numbered junction on
    // the driver's roadway now says its number alone.
    for forward in [true, false] {
        assert!(
            signs("minneapolis_mn_us", "des_moines_ia_us", "9B", forward)
                .iter()
                .all(|(via, places)| via.is_empty() && places.is_empty())
        );
    }
}

#[test]
fn test_no_exit_54_by_nashville_names_opryland() {
    // Opryland came from the northbound ramp (B2 extra case).
    let world = get_world();
    for leg in world
        .legs
        .iter()
        .filter(|l| l.a == "nashville_tn_us" || l.b == "nashville_tn_us")
    {
        for ix in leg.interchanges().iter().filter(|ix| ix.exit_ref == "54") {
            assert!(
                !ix.destinations.iter().any(|d| d.contains("Opry")),
                "{} to {}: {:?}",
                leg.a,
                leg.b,
                ix.destinations
            );
        }
    }
}
