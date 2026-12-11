//! The road a load is posted on is the road dispatch sends it by default:
//! the board's miles, the board's hours and the route menu's first option
//! all come from one road.

use crate::data_support::world;
use ff_core::data::world_models::{CrossingLoad, Route};
use ff_core::models::jobs::{posted_route, route_drive_hours, JobBoard, OfferOptions};

const EVERY_CREDENTIAL: &[&str] = &[
    "manual_transmission",
    "refrigerated",
    "flatbed_securement",
    "heavy_haul",
    "high_value",
    "livestock_handling",
    "doubles_triples",
    "tank",
    "hazmat",
    "twic",
    "lcv",
];

fn runs_durango_to_montrose(route: &Route) -> bool {
    route.legs.iter().any(|leg| {
        let ends = [leg.a.as_str(), leg.b.as_str()];
        ends.contains(&"durango_co_us") && ends.contains(&"montrose_co_us")
    })
}

/// The route menu's first option is the road the search finds. Ranked by
/// miles alone, the road over the warned US-550 passes came first wherever
/// it was a few miles shorter, so dispatch sent a company driver over the
/// Million Dollar Highway while the board posted the way round (2 seeds at
/// every city: 3 loads of 19,800, 22 miles apart).
#[test]
fn the_first_route_option_is_the_road_the_board_posts() {
    let world = world();
    for (from, to) in [
        ("alamogordo_nm_us", "montrose_co_us"),
        ("montrose_co_us", "socorro_nm_us"),
        ("delta_co_us", "las_vegas_nm_us"),
    ] {
        let posted = world
            .supported_route(from, to, None)
            .unwrap()
            .expect("a road");
        let options = world.supported_route_options(from, to, 3).unwrap();
        assert_eq!(options[0].cities, posted.cities, "{from} to {to}");
        assert!(!runs_durango_to_montrose(&options[0]), "{from} to {to}");
        assert!(
            options.iter().any(runs_durango_to_montrose),
            "{from} to {to} still offers the pass as another way"
        );
    }
}

/// A placarded load that the Eisenhower tunnel turns away is posted on its
/// legal road over Loveland Pass, so the board plans its hours there.
#[test]
fn a_placarded_load_is_posted_on_its_legal_road() {
    let world = world();
    let load = CrossingLoad::standard_rig(true).with_cargo("hazardous", false, 30_000);
    let open = world
        .supported_route("denver_co_us", "silverthorne_co_us", None)
        .unwrap()
        .expect("open road");
    let legal = world
        .legal_route("denver_co_us", "silverthorne_co_us", &load)
        .unwrap()
        .expect("legal road");
    let posted = posted_route(
        world,
        "denver_co_us",
        "silverthorne_co_us",
        "hazardous",
        &load,
    )
    .expect("posted road");
    let ids = |r: &Route| r.legs.iter().map(|leg| leg.id).collect::<Vec<_>>();
    assert_eq!(ids(&posted), ids(&legal));
    assert_ne!(ids(&posted), ids(&open));
    let posted_h = route_drive_hours(Some(&posted), 0.0, Some(world));
    let open_h = route_drive_hours(Some(&open), 0.0, Some(world));
    assert!(
        (posted_h - open_h).abs() > 0.05,
        "the legal road plans its own hours: {posted_h:.2} against {open_h:.2}"
    );
}

/// Every load on these boards posts the miles of the road it is posted on,
/// whatever it hauls: placards around the I-70 tunnel, twins on their lane,
/// plain freight on the road the search finds around the warned pass.
#[test]
fn board_miles_are_the_posted_road_miles() {
    let world = world();
    let mut detoured = 0;
    // Barnstable's placarded loads leave by the Boston tunnels' detour and
    // Akron's twins by their lane; the rest sit by the warned pass.
    for city in [
        "barnstable_ma_us",
        "akron_oh_us",
        "montrose_co_us",
        "alamogordo_nm_us",
        "delta_co_us",
    ] {
        for seed in 0..2 {
            let jobs = JobBoard::seeded(world, seed).offers(
                city,
                EVERY_CREDENTIAL,
                OfferOptions {
                    count: 12,
                    level: 30,
                    ..Default::default()
                },
            );
            for job in jobs.iter().filter(|j| j.ferry.is_none() && !j.bobtail) {
                let route = job.posted_route(world).expect("a posted road");
                assert!(
                    (route.miles() - job.distance_mi).abs() <= job.distance_mi * 0.02,
                    "{} to {} ({}): posted {} miles, road {}",
                    job.origin,
                    job.destination,
                    job.cargo.key,
                    job.distance_mi,
                    route.miles()
                );
                let open = world
                    .supported_route(&job.origin, &job.destination, None)
                    .unwrap()
                    .expect("open road");
                if route.cities != open.cities {
                    detoured += 1;
                }
            }
        }
    }
    assert!(detoured > 0, "no load on these boards runs a detour");
}
