//! The settlement's route line for a load that crossed on a ferry.

use super::*;

/// The route of a load that crossed on a ferry: the road to the port, the
/// crossing, and the road after it (Brief D, ruling 2). `after` is the
/// drive from the far port, as spoken; the port town the crossing names
/// leaves it. `None` for a load that did not ride.
pub(crate) fn ferry_route_line(
    world: &ff_core::data::world::World,
    job: &Job,
    after: &[String],
) -> Option<String> {
    let ferry = job.ferry.as_ref().filter(|f| f.crossed())?;
    let spoken = |key: &str| world.spoken_city(key, Some(false));
    let depart = spoken(&ferry.depart_city);
    let arrive = spoken(&ferry.arrive_city);
    let before = unique_consecutive(
        &ferry
            .to_port_cities
            .iter()
            .map(|c| spoken(c))
            .collect::<Vec<_>>(),
    );
    let after: Vec<String> = after
        .iter()
        .skip_while(|c| **c == arrive)
        .cloned()
        .collect();
    let road_before = (before.len() > 1).then(|| before.join(" to "));
    let road_after = (!after.is_empty()).then(|| after.join(" to "));
    Some(match (road_before, road_after) {
        (Some(before), None) => format!("Route: {before}, then the ferry to {arrive}."),
        (None, None) => format!("Route: the ferry from {depart} to {arrive}."),
        (None, Some(after)) => {
            format!("Route: the ferry from {depart} to {arrive}, then {after}.")
        }
        (Some(before), Some(after)) => {
            format!("Route: {before}, the ferry to {arrive}, then {after}.")
        }
    })
}

#[cfg(test)]
mod ferry_route_tests {
    use super::*;
    use crate::app::testing::TestApp;
    use ff_core::models::jobs::cargo_type;
    use ff_core::models::jobs::ferry_lane::FerryLoad;
    use ff_core::sim::ferry::{FerryPassage, Sailing};

    fn crossed(depart: &str, arrive: &str, to_port_cities: &[&str]) -> Job {
        let mut job = Job::new(
            cargo_type("food").expect("food"),
            12.0,
            "Seattle",
            "x",
            "Juneau",
            90.0,
            900.0,
            9.0,
        );
        job.ferry = Some(FerryLoad {
            from: String::new(),
            to: String::new(),
            depart_city: depart.to_string(),
            arrive_city: arrive.to_string(),
            to_port_mi: 0.0,
            from_port_mi: 0.0,
            fare_usd: 0.0,
            after_road_h: 0.0,
            to_port_h: 0.0,
            passage: FerryPassage::Landed(Sailing {
                from: String::new(),
                to: String::new(),
                check_in_by_h: 0.0,
                departs_h: 0.0,
                arrives_h: 0.0,
            }),
            final_stop: None,
            empty: false,
            to_port_cities: to_port_cities.iter().map(|c| c.to_string()).collect(),
        });
        job
    }

    fn line(app: &TestApp, job: &Job, after: &[&str]) -> String {
        let after: Vec<String> = after.iter().map(|c| c.to_string()).collect();
        ferry_route_line(app.ctx.world, job, &after).expect("a crossed load")
    }

    #[test]
    fn the_route_names_the_crossing_in_each_of_its_four_shapes() {
        let app = TestApp::new();
        let road_then_ferry = crossed(
            "bellingham_wa_us",
            "juneau_ak_us",
            &["seattle_wa_us", "bellingham_wa_us"],
        );
        assert_eq!(
            line(&app, &road_then_ferry, &["Juneau"]),
            "Route: Seattle to Bellingham, then the ferry to Juneau."
        );
        let ferry_only = crossed(
            "haines_ak_us",
            "bellingham_wa_us",
            &["haines_ak_us", "haines_ak_us"],
        );
        assert_eq!(
            line(&app, &ferry_only, &["Bellingham"]),
            "Route: the ferry from Haines to Bellingham."
        );
        let ferry_then_road = crossed(
            "juneau_ak_us",
            "bellingham_wa_us",
            &["juneau_ak_us", "juneau_ak_us"],
        );
        assert_eq!(
            line(
                &app,
                &ferry_then_road,
                &["Bellingham", "Seattle", "Portland"]
            ),
            "Route: the ferry from Juneau to Bellingham, then Seattle to Portland."
        );
        let both = crossed(
            "haines_ak_us",
            "bellingham_wa_us",
            &["anchorage_ak_us", "tok_ak_us", "haines_ak_us"],
        );
        assert_eq!(
            line(&app, &both, &["Bellingham", "Seattle"]),
            "Route: Anchorage to Tok to Haines, the ferry to Bellingham, then Seattle."
        );
        // A load that never rode keeps the plain line.
        let mut plain = both.clone();
        plain.ferry = None;
        assert!(ferry_route_line(app.ctx.world, &plain, &[]).is_none());
    }
}
