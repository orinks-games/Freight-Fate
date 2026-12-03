//! How long the dispatch board takes to open: the work between Enter on
//! "Dispatch board" at the terminal and the board's first line.
//!
//! Deliberately `#[ignore]`d: it is a measurement, not an assertion. Run it
//! in RELEASE, since a debug build says nothing about what a player waits:
//!
//! ```text
//! cargo test --release -p freight-fate --test it -- board_open_timing \
//!     --ignored --nocapture --test-threads 1
//! ```
//!
//! Each career is opened three ways. "Cold" is the first board in a city in
//! this process, before the background warm-up has run. "Warmed" is the same
//! after `warm_dispatch_routes` has filled the route caches, which is what a
//! driver who waits a moment at the terminal gets. "Reopen" is a second open
//! of the same board, which restores it from the save.

use std::time::Instant;

use ff_core::data::world::route_searches_run;
use ff_core::models::business::COMPANY_DRIVER;
use ff_core::models::career::LEVEL_XP;
use ff_core::models::jobs::relay::warm_dispatch_routes;
use ff_core::models::profile::Profile;
use freight_fate::app::testing::TestApp;
use freight_fate::states::base::Key;
use freight_fate::states::city::open_freight_market;

use crate::states_city_support::key;

/// The most route searches a first board may run (see the test below).
const ROUTE_SEARCH_BUDGET: usize = 60;

struct Career {
    label: &'static str,
    city: &'static str,
    carrier: &'static str,
    level: usize,
    deliveries: i64,
}

const CAREERS: &[Career] = &[
    Career {
        label: "Chicago new hire",
        city: "chicago_il_us",
        carrier: "northstar",
        level: 1,
        deliveries: 0,
    },
    Career {
        label: "Chicago level 12",
        city: "chicago_il_us",
        carrier: "northstar",
        level: 12,
        deliveries: 60,
    },
    Career {
        label: "Atlanta level 20",
        city: "atlanta_ga_us",
        carrier: "northstar",
        level: 20,
        deliveries: 150,
    },
    Career {
        label: "Seattle level 12",
        city: "seattle_wa_us",
        carrier: "chehalis_freight",
        level: 12,
        deliveries: 60,
    },
    Career {
        label: "Anchorage level 12",
        city: "anchorage_ak_us",
        carrier: "chatanika_freight",
        level: 12,
        deliveries: 60,
    },
    Career {
        label: "Fairbanks Northstar (away)",
        city: "fairbanks_ak_us",
        carrier: "northstar",
        level: 8,
        deliveries: 40,
    },
    Career {
        label: "Toronto level 12",
        city: "toronto_on_ca",
        carrier: "port_lands_cartage",
        level: 12,
        deliveries: 60,
    },
    Career {
        label: "Juneau level 12",
        city: "juneau_ak_us",
        carrier: "chatanika_freight",
        level: 12,
        deliveries: 60,
    },
];

fn stage(app: &mut TestApp, career: &Career) {
    let mut p = Profile::named_in(career.label, career.city);
    p.achievements.push("first_day".to_string());
    p.business_status = COMPANY_DRIVER.to_string();
    p.carrier_key = career.carrier.to_string();
    p.career.xp = LEVEL_XP[career.level - 1];
    p.career.deliveries = career.deliveries;
    app.ctx.profile = Some(p);
    app.ctx.dispatch_board_seed = Some(7);
}

fn open_ms(app: &mut TestApp) -> (f64, usize) {
    let start = Instant::now();
    let jobs = open_freight_market(&mut app.ctx);
    app.ctx.run_deferred();
    let ms = start.elapsed().as_secs_f64() * 1000.0;
    key(app, Key::Escape);
    (ms, jobs.len())
}

#[test]
#[ignore = "a timing measurement; run in release with --ignored --nocapture"]
fn board_open_timing() {
    let start = Instant::now();
    let world = ff_core::data::world::get_world();
    println!(
        "world load: {:.1}ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
    let start = Instant::now();
    let mut app = TestApp::new();
    println!(
        "headless app: {:.1}ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
    println!(
        "{:<28} {:>9} {:>9} {:>9} {:>9} {:>5}",
        "career", "cold", "warm-up", "warmed", "reopen", "rows"
    );
    if std::env::var_os("FF_TIMING_LOADS").is_some() {
        let lap = |label: &str, start: Instant| {
            println!("{label}: {:.1}ms", start.elapsed().as_secs_f64() * 1000.0)
        };
        let t = Instant::now();
        let _ = world.city_service_data();
        lap("city services", t);
        let t = Instant::now();
        let _ = world.facility_endpoints();
        lap("facility endpoints", t);
        let t = Instant::now();
        let _ = world.facility_approaches();
        lap("facility approaches", t);
        let t = Instant::now();
        let _ = world.local_approaches();
        lap("local approaches", t);
        let t = Instant::now();
        let _ = world.local_geometries();
        lap("local geometry", t);
    }
    if std::env::var_os("FF_TIMING_FIRST").is_some() {
        let start = Instant::now();
        warm_dispatch_routes(world, "chicago_il_us");
        println!(
            "first warm-up (routes only): {:.1}ms",
            start.elapsed().as_secs_f64() * 1000.0
        );
    }
    for career in CAREERS {
        stage(&mut app, career);
        let (cold, rows) = open_ms(&mut app);
        // The same career again: a fresh board, route caches now hot.
        stage(&mut app, career);
        let start = Instant::now();
        warm_dispatch_routes(world, career.city);
        let warm_up = start.elapsed().as_secs_f64() * 1000.0;
        let (warmed, _) = open_ms(&mut app);
        let (reopen, _) = open_ms(&mut app);
        println!(
            "{:<28} {:>7.1}ms {:>7.1}ms {:>7.1}ms {:>7.1}ms {:>5}",
            career.label, cold, warm_up, warmed, reopen, rows
        );
    }
}

/// The first board in a city searches the map a handful of times: out to
/// every city from here and from each relay town, and a few searches for
/// loads that need their own road. A board that went back to one search per
/// city on the map took seconds to open and would run thousands here; this one
/// ran 18 when the budget was set.
#[test]
fn a_first_board_in_a_city_runs_a_handful_of_route_searches() {
    let mut app = TestApp::new();
    stage(
        &mut app,
        &Career {
            label: "Search Budget",
            city: "spokane_wa_us",
            carrier: "chehalis_freight",
            level: 12,
            deliveries: 60,
        },
    );
    let before = route_searches_run();
    let jobs = open_freight_market(&mut app.ctx);
    let searches = route_searches_run() - before;
    println!("route searches: {searches}");
    assert!(!jobs.is_empty());
    assert!(
        searches <= ROUTE_SEARCH_BUDGET,
        "the board ran {searches} route searches"
    );
}
