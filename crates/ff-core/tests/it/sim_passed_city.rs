//! A city the route only passes holds the highway's speed on every highway,
//! not only between two Interstates (`sim::through_town`).
//!
//! A player, 2026-12-09: changing highways at a city still dropped the
//! limit to 30. Joplin (I-44 to US-69) read 25 for 8.5 miles, Sherman and
//! McKinney on US-75 read 30, Paducah (I-69 to US-51) 35 for 11 miles, and
//! no Canadian city had a window at all. The owner's rule, 2026-12-08:
//! passing a city, a real 45 to 50 drop stays, never 25 to 30.

use std::collections::BTreeMap;

use ff_core::sim::through_town::{street_mph, ThroughTownKind, THROUGH_TOWN_GAP_MI};
use ff_core::sim::trip::Trip;
use ff_core::sim::trip_models::{approach_shed_mi, highway_class};
use ff_core::units::MILES_TO_KM;

use crate::sim_support::*;
use crate::sim_through_town::LONG_ROUTES;

fn node_of(trip: &Trip, city: &str) -> usize {
    trip.route
        .cities
        .iter()
        .position(|c| c == city)
        .unwrap_or_else(|| panic!("{city} not on {:?}", trip.route.cities))
}

/// The lowest limit within `d` miles of a route mile, and where.
fn lowest_near(trip: &Trip, at: f64, d: f64) -> (f64, f64) {
    let mut low = (f64::INFINITY, at);
    let mut mile = (at - d).max(0.0);
    while mile <= (at + d).min(trip.total_miles()) {
        let limit = trip.corridor_limit_at(mile);
        if limit < low.0 {
            low = (limit, mile);
        }
        mile += 0.05;
    }
    low
}

#[test]
fn springfield_to_muskogee_passes_joplin_with_nothing_under_45() {
    let trip = make_trip(world(), "springfield_mo_us", "muskogee_ok_us", 1);
    let k = node_of(&trip, "joplin_mo_us");
    assert_eq!(highway_class(&trip.route.legs[k - 1].highway), "interstate");
    assert_eq!(trip.route.legs[k].highway, "US-69");
    let node = trip.leg_starts[k];
    assert!(trip.raw_corridor_limit_at(node) < 45.0, "Joplin's streets");
    let (low, at) = lowest_near(&trip, node, 10.0);
    assert!(low >= 45.0, "{low} at {:+.2} from Joplin", at - node);
    // The cue for US-69 is still at the change of highway.
    let cue = trip
        .navigation_cues
        .iter()
        .find(|c| c.key == format!("maneuver:{k}"))
        .expect("the cue for US-69");
    assert_eq!(cue.at_mi, node);
    assert!(cue.near_text.contains("US-69"), "{}", cue.near_text);
}

#[test]
fn dallas_to_durant_passes_mckinney_and_sherman_at_highway_speed() {
    let trip = make_trip(world(), "dallas_tx_us", "durant_ok_us", 1);
    for city in ["mckinney_tx_us", "sherman_tx_us"] {
        let k = node_of(&trip, city);
        let node = trip.leg_starts[k];
        assert!(trip.raw_corridor_limit_at(node) < 45.0, "{city}'s streets");
        let (low, at) = lowest_near(&trip, node, 10.0);
        assert!(low >= 55.0, "{city}: {low} at {:+.2}", at - node);
    }
}

#[test]
fn atoka_keeps_its_45_and_is_not_raised() {
    let trip = make_trip(world(), "muskogee_ok_us", "durant_ok_us", 1);
    let k = node_of(&trip, "atoka_ok_us");
    let node = trip.leg_starts[k];
    assert_eq!(trip.raw_corridor_limit_at(node), 45.0);
    assert_eq!(trip.corridor_limit_at(node), 45.0);
    let mut mile = node - 1.4;
    while mile <= node + 1.4 {
        assert!(trip.corridor_limit_at(mile) <= 45.0, "{:+.2}", mile - node);
        mile += 0.05;
    }
}

#[test]
fn regina_to_winnipeg_passes_brandon_at_70_kmh_or_more() {
    let trip = make_trip(world(), "regina_sk_ca", "winnipeg_mb_ca", 1);
    let k = node_of(&trip, "brandon_mb_ca");
    let node = trip.leg_starts[k];
    let floor = street_mph(false, true);
    assert!(
        trip.raw_corridor_limit_at(node) < floor,
        "Brandon's streets"
    );
    let (low, at) = lowest_near(&trip, node, 10.0);
    assert!(
        low * MILES_TO_KM >= 70.0 - 1e-6,
        "{:.1} km/h at {:+.2}",
        low * MILES_TO_KM,
        at - node
    );
    let window = trip
        .through_towns
        .iter()
        .find(|w| w.kind == ThroughTownKind::Passed && w.node == k)
        .expect("a window at Brandon");
    let kmh = window.held_mph * MILES_TO_KM;
    assert!((kmh - kmh.round()).abs() < 1e-6, "{kmh}");
    assert_eq!(kmh.round() % 10.0, 0.0, "{kmh}");
}

#[test]
fn a_border_city_gets_no_window() {
    let trip = make_trip(world(), "detroit_mi_us", "london_on_ca", 1);
    for city in ["port_huron_mi_us", "sarnia_on_ca"] {
        let k = node_of(&trip, city);
        assert!(
            !trip.through_towns.iter().any(|w| w.node == k),
            "{city}: {:?}",
            trip.through_towns
        );
        let node = trip.leg_starts[k];
        assert_eq!(
            trip.corridor_limit_at(node),
            trip.raw_corridor_limit_at(node)
        );
    }
}

#[test]
fn us_40_keeps_craig_and_steamboat_springs() {
    // Real towns the leg runs through mid-leg, far from any passed city.
    let trip = make_trip(world(), "denver_co_us", "salt_lake_city_ut_us", 1);
    assert_eq!(trip.route.legs.len(), 1);
    assert!(trip
        .through_towns
        .iter()
        .all(|w| w.kind != ThroughTownKind::Passed));
    let total = trip.total_miles();
    // The probe's spans, leg miles from Salt Lake City, read from Denver.
    for (name, from, to) in [("Craig", 288.2, 292.9), ("Steamboat Springs", 333.4, 336.8)] {
        let (a, b) = (total - to, total - from);
        let mut low = f64::INFINITY;
        let mut mile = a;
        while mile <= b {
            assert_eq!(
                trip.corridor_limit_at(mile),
                trip.raw_corridor_limit_at(mile),
                "{name} {mile:.2}"
            );
            low = low.min(trip.corridor_limit_at(mile));
            mile += 0.05;
        }
        assert_eq!(low, 25.0, "{name}");
    }
}

// -- The sweep ---------------------------------------------------------------

/// Routes through cities on US, state and Canadian highways, swept both
/// ways beside `LONG_ROUTES`.
pub(crate) const PASSED_ROUTES: &[(&str, &str)] = &[
    ("springfield_mo_us", "muskogee_ok_us"),
    ("dallas_tx_us", "durant_ok_us"),
    ("joplin_mo_us", "atoka_ok_us"),
    ("muskogee_ok_us", "durant_ok_us"),
    ("seattle_wa_us", "pendleton_or_us"),
    ("washington_dc_us", "greensboro_nc_us"),
    ("evansville_in_us", "memphis_tn_us"),
    ("macon_ga_us", "jacksonville_fl_us"),
    ("roswell_nm_us", "lubbock_tx_us"),
    ("los_angeles_ca_us", "fresno_ca_us"),
    ("sacramento_ca_us", "bakersfield_ca_us"),
    ("liberal_ks_us", "great_bend_ks_us"),
    ("calgary_ab_ca", "edmonton_ab_ca"),
    ("regina_sk_ca", "winnipeg_mb_ca"),
    ("vancouver_bc_ca", "kamloops_bc_ca"),
    ("sault_ste_marie_on_ca", "thunder_bay_on_ca"),
    ("montreal_qc_ca", "quebec_city_qc_ca"),
    ("moncton_nb_ca", "halifax_ns_ca"),
    ("saskatoon_sk_ca", "edmonton_ab_ca"),
    ("buffalo_ny_us", "toronto_on_ca"),
    ("detroit_mi_us", "london_on_ca"),
];

fn spoken(mph: f64, canada: bool) -> String {
    if canada {
        format!("{:.0} km/h", mph * MILES_TO_KM)
    } else {
        format!("{mph:.0}")
    }
}

/// Past every passed node, inside the window and out to the gap beyond it,
/// nothing reads under that side's street threshold, except where the scan
/// reached its limit or a bend that costs the truck at the held limit keeps
/// the road's own posting. Prints the tally the calibration quotes.
#[test]
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "a sweep over 90 routes; cargo test-all runs it"
)]
fn no_passed_city_reads_under_its_street_threshold_near_the_node() {
    let mut routes: Vec<(&str, &str)> = Vec::new();
    for (a, b) in LONG_ROUTES.iter().chain(PASSED_ROUTES) {
        routes.push((a, b));
        routes.push((b, a));
    }
    let mut nodes = 0;
    let mut border = 0;
    let mut by_class: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut held: BTreeMap<String, usize> = BTreeMap::new();
    let mut under_55 = Vec::new();
    let mut excused = Vec::new();
    let mut failures = Vec::new();
    let mut beyond_gap = 0.0;
    for (from, to) in &routes {
        let trip = make_trip(world(), from, to, 1);
        let country = |i: usize| {
            world()
                .cities
                .get(&trip.route.cities[i])
                .map(|c| c.country.clone())
        };
        for k in 1..trip.route.legs.len() {
            nodes += 1;
            let city = &trip.route.cities[k];
            let window = trip
                .through_towns
                .iter()
                .find(|w| w.kind == ThroughTownKind::Passed && w.node == k);
            if country(k) != country(k - 1) || country(k) != country(k + 1) {
                border += 1;
                if window.is_some() {
                    failures.push(format!(
                        "{from} to {to}: a window at the border city {city}"
                    ));
                }
                continue;
            }
            let canada = country(k).as_deref() == Some("CA");
            let interstate = |i: usize| highway_class(&trip.route.legs[i].highway) == "interstate";
            let class = match (interstate(k - 1), interstate(k)) {
                (true, true) => "Interstate both sides",
                (false, false) if canada => "Canadian highway",
                (false, false) => "US or state route both sides",
                _ => "Interstate one side",
            };
            let entry = by_class.entry(class).or_default();
            entry.0 += 1;
            let node = trip.leg_starts[k];
            let Some(window) = window else {
                // No window: nothing near the node is off the highway.
                for (i, sign) in [(k - 1, -1.0), (k, 1.0)] {
                    let street = street_mph(interstate(i), canada);
                    let limit = (trip.route.legs[i].miles / 2.0).min(10.0);
                    let mut d = 0.05;
                    while d <= THROUGH_TOWN_GAP_MI.min(limit) {
                        if trip.corridor_limit_at(node + sign * d) < street - 1e-6 {
                            failures.push(format!("{from} to {to}: {city} has no window and reads under {street:.1} at {:+.2}", sign * d));
                            break;
                        }
                        d += 0.05;
                    }
                }
                continue;
            };
            entry.1 += 1;
            *held
                .entry(format!("{class}: {}", spoken(window.held_mph, canada)))
                .or_default() += 1;
            if (!interstate(k - 1) || !interstate(k)) && window.held_mph < 55.0 {
                under_55.push(format!(
                    "{from} to {to}: {city} [{} -> {}] holds {}, the posting {:+.2} from the node",
                    trip.route.legs[k - 1].highway,
                    trip.route.legs[k].highway,
                    spoken(window.held_mph, canada),
                    window.source_mi - node
                ));
            }
            // Inside, the held limit is the lower side's, raised to that
            // side's threshold: never under the lower of the two thresholds.
            let floor =
                street_mph(interstate(k - 1), canada).min(street_mph(interstate(k), canada));
            for (i, sign, edge) in [
                (k - 1, -1.0, node - window.from_mi),
                (k, 1.0, window.to_mi - node),
            ] {
                let street = street_mph(interstate(i), canada);
                let limit = (trip.route.legs[i].miles / 2.0).min(10.0);
                let reached_limit = edge >= limit - 0.1;
                // A bend past the edge that costs the truck at the held
                // limit keeps the road's posting before it.
                let kept_bend = trip.curves.iter().find(|c| {
                    if c.start_mi.min(c.end_mi) > node + 12.0
                        || c.start_mi.max(c.end_mi) < node - 12.0
                    {
                        return false;
                    }
                    let lo = (c.start_mi.min(c.end_mi) - node) * sign;
                    let hi = (c.start_mi.max(c.end_mi) - node) * sign;
                    let (near, far) = (lo.min(hi), lo.max(hi));
                    let shed = approach_shed_mi(window.held_mph, trip.stray_bend_safe_mph(c));
                    far > edge - 0.1
                        && near <= edge + THROUGH_TOWN_GAP_MI + shed
                        && trip.stray_bend_safe_mph(c) < window.held_mph
                });
                let mut d = 0.05;
                let mut low_miles = 0.0;
                while d <= limit {
                    let limit_here = trip.corridor_limit_at(node + sign * d);
                    if window.contains(node + sign * d) {
                        if limit_here < floor - 1e-6 {
                            failures.push(format!(
                                "{from} to {to}: {city} reads {limit_here} inside its window at {:+.2}",
                                sign * d
                            ));
                        }
                    } else if limit_here < street - 1e-6 {
                        if d <= edge + THROUGH_TOWN_GAP_MI {
                            low_miles += 0.05;
                        } else {
                            beyond_gap += 0.05;
                        }
                    }
                    d += 0.05;
                }
                if low_miles > 0.0 {
                    let why = if reached_limit {
                        "the scan reached its limit".to_string()
                    } else if let Some(c) = kept_bend {
                        format!(
                            "a bend at {:+.2} ({} ft) costs above {:.0}",
                            c.start_mi - node,
                            c.min_radius_ft,
                            trip.stray_bend_safe_mph(c)
                        )
                    } else {
                        failures.push(format!(
                            "{from} to {to}: {city} reads under {} within the gap past its window ({:+.2})",
                            spoken(street, canada),
                            sign * edge
                        ));
                        continue;
                    };
                    excused.push(format!(
                        "{from} to {to}: {city}, {low_miles:.2} mi under {} past {:+.2}: {why}",
                        spoken(street, canada),
                        sign * edge
                    ));
                }
            }
        }
    }
    println!(
        "{} routes, {nodes} passed nodes, {border} at a border",
        routes.len()
    );
    for (class, (n, w)) in &by_class {
        println!("  {class}: {n} nodes, {w} with a window");
    }
    println!("Held limits:");
    for (line, n) in &held {
        println!("  {line}: {n}");
    }
    println!("Off-Interstate windows held under 55:");
    for line in &under_55 {
        println!("  {line}");
    }
    println!("Excused:");
    for line in &excused {
        println!("  {line}");
    }
    println!("{beyond_gap:.1} miles under the threshold farther than the gap past a window, within the reach");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
