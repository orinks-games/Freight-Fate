//! What the driver hears when a live weather check fails, and at the
//! Canadian border (Liam Erven's stream, 2026-12-20: "The latest live
//! weather check failed" on the way to the border, live again five minutes
//! later).
//!
//! The drive's provider is the real one, run inline on a clock the test
//! moves, over fetches the test scripts per service. Retries inside one
//! check are `ff_core`'s (`sim/real_weather/retry.rs`); here a scripted
//! failure is a check that failed after them.

use std::sync::{Arc, Mutex};

use ff_core::sim::real_weather::{Observation, RealWeatherProvider};
use ff_core::sim::weather_service::WeatherService;
use freight_fate::playtest::harness::{PlaytestHarness, RouteSetup};

use ff_core::sim::trip_models::TripEventKind;

use crate::transcript_cruise_support::DT;

/// The wall clock the observations are stamped against.
const NOW: f64 = 2_000_000_000.0;

type Answer = Result<Observation, String>;

/// One service's scripted answer, and how many checks reached it.
struct Feed {
    answer: Mutex<Answer>,
    checks: Mutex<usize>,
}

impl Feed {
    fn new(text: &str) -> Arc<Self> {
        Arc::new(Self {
            answer: Mutex::new(Ok(reading(text))),
            checks: Mutex::new(0),
        })
    }

    fn set(&self, answer: Answer) {
        *self.answer.lock().unwrap() = answer;
    }

    fn fail(&self) {
        self.set(Err(
            "every station failed: KBLI: The connection timed out.".into()
        ));
    }

    fn checks(&self) -> usize {
        *self.checks.lock().unwrap()
    }

    fn fetch(self: &Arc<Self>) -> ff_core::sim::real_weather::FetchFn {
        let feed = Arc::clone(self);
        Arc::new(move |_, _| {
            *feed.checks.lock().unwrap() += 1;
            feed.answer.lock().unwrap().clone()
        })
    }
}

/// A reading ten minutes old.
fn reading(text: &str) -> Observation {
    Observation::new(text, 8.0, Some(6.0), Some(10.0)).observed_at(NOW - 600.0)
}

struct LiveRig {
    harness: PlaytestHarness,
    us: Arc<Feed>,
    ca: Arc<Feed>,
    clock: Arc<Mutex<f64>>,
    /// The weather lines the trip has given the cab since the first reading.
    said: Vec<String>,
}

impl LiveRig {
    /// A drive from `origin` to `destination` with real weather on and the
    /// scripted provider installed, run until its first reading lands.
    fn start(origin: &str, destination: &str) -> Self {
        let mut harness = PlaytestHarness::new();
        harness.app.ctx.settings.real_weather = true;
        harness.start_route(
            origin,
            destination,
            RouteSetup::seeded(0).named("Border Weather"),
        );
        harness.with_drive(|d, _| {
            d.departure_checked = true;
            d.truck_mut().set_air_ready(false);
        });
        let us = Feed::new("Light Rain");
        let ca = Feed::new("Cloudy");
        let clock = Arc::new(Mutex::new(0.0));
        let read = Arc::clone(&clock);
        let provider = RealWeatherProvider::new(us.fetch())
            .with_canada_fetch(ca.fetch())
            .with_threaded(false)
            .with_clock(Arc::new(move || *read.lock().unwrap()))
            .with_wall_clock(Arc::new(|| NOW));
        harness.with_drive(move |d, _| {
            d.weather_mut().provider = Some(Box::new(provider));
            d.weather_mut().live = false;
        });
        let mut rig = Self {
            harness,
            us,
            ca,
            clock,
            said: Vec::new(),
        };
        rig.run();
        assert_eq!(rig.source(), "live");
        rig.said.clear();
        rig
    }

    /// Move the provider's clock.
    fn advance(&mut self, seconds: f64) {
        *self.clock.lock().unwrap() += seconds;
    }

    /// A few trip updates, keeping what the trip said. The weather lines
    /// are trip events the cab speaks as ambient lines; the events are what
    /// the cab is given to say.
    fn run(&mut self) {
        for _ in 0..5 {
            let said: Vec<String> = self.harness.with_drive(|d, _| {
                d.trip
                    .update(DT)
                    .iter()
                    .filter(|event| event.kind == TripEventKind::WeatherChange)
                    .map(|event| event.text().to_string())
                    .collect()
            });
            self.said.extend(said);
        }
    }

    fn source(&self) -> &'static str {
        self.harness.read_drive(|d| d.trip.weather_source_status)
    }

    fn service(&self) -> Option<WeatherService> {
        self.harness.read_drive(|d| d.trip.weather.live_service())
    }

    fn check(&self) -> &'static str {
        self.harness.read_drive(|d| d.trip.weather.live_check_key())
    }

    fn report_age(&mut self) -> String {
        self.harness
            .with_drive(|d, _| d.trip.weather.observation_age_value())
    }

    fn heard(&self, needle: &str) -> usize {
        self.said
            .iter()
            .filter(|line| line.contains(needle))
            .count()
    }

    /// The first mile past the border on this route, and the service there.
    fn border_mile(&self) -> f64 {
        self.harness.read_drive(|d| {
            let start = d.trip.live_weather_service(d.trip.position_mi);
            let mut mile = d.trip.position_mi;
            while mile < d.trip.total_miles() {
                if d.trip.live_weather_service(mile) != start {
                    return mile;
                }
                mile += 0.1;
            }
            panic!("this route never leaves its country");
        })
    }

    /// Put the truck `past` miles beyond the border.
    fn cross(&mut self, past: f64) {
        let mile = self.border_mile() + past;
        self.harness.with_drive(|d, _| d.trip.position_mi = mile);
        self.run();
    }
}

const FAILED: &str = "The latest live weather check failed";

#[test]
fn into_canada_the_us_reading_serves_until_environment_canada_answers() {
    let mut rig = LiveRig::start("Bellingham", "Abbotsford");
    assert_eq!(rig.service(), Some(WeatherService::UnitedStates));
    rig.ca.fail();
    rig.cross(1.0);
    assert_eq!(rig.service(), Some(WeatherService::Canada));
    assert!(
        rig.ca.checks() >= 1,
        "the first Canadian check starts at the line"
    );
    // The Washington reading holds the sky, as last-known, with its own age.
    assert_eq!(rig.source(), "last_known");
    assert_eq!(rig.check(), "failed");
    assert_eq!(rig.report_age(), "10 minutes old");
    assert_eq!(rig.heard(FAILED), 0, "{:#?}", rig.said);

    // Environment Canada answers on its next check.
    rig.ca.set(Ok(reading("Cloudy")));
    rig.advance(61.0);
    rig.run();
    assert_eq!(rig.source(), "live");
    assert_eq!(rig.check(), "answered");
    assert_eq!(rig.heard(FAILED), 0, "{:#?}", rig.said);
}

#[test]
fn into_washington_the_canadian_reading_serves_until_the_nws_answers() {
    let mut rig = LiveRig::start("Abbotsford", "Bellingham");
    assert_eq!(rig.service(), Some(WeatherService::Canada));
    rig.us.fail();
    rig.cross(1.0);
    assert_eq!(rig.service(), Some(WeatherService::UnitedStates));
    assert_eq!(rig.source(), "last_known");
    assert_eq!(rig.report_age(), "10 minutes old");
    assert_eq!(rig.heard(FAILED), 0, "{:#?}", rig.said);

    rig.us.set(Ok(reading("Light Rain")));
    rig.advance(61.0);
    rig.run();
    assert_eq!(rig.source(), "live");
    assert_eq!(rig.heard(FAILED), 0, "{:#?}", rig.said);
}

#[test]
fn an_outage_is_said_once_and_recovery_once() {
    let mut rig = LiveRig::start("Bellingham", "Abbotsford");
    // The reading is due for a refresh, and the check fails.
    rig.us.fail();
    rig.advance(5.0 * 60.0);
    rig.run();
    assert_eq!(rig.source(), "last_known");
    assert_eq!(rig.heard(FAILED), 1, "{:#?}", rig.said);
    // Each later failed check, a minute apart, is silent.
    for _ in 0..4 {
        rig.advance(61.0);
        rig.run();
    }
    assert!(rig.us.checks() >= 5);
    assert_eq!(rig.heard(FAILED), 1, "{:#?}", rig.said);
    // The age keeps counting honestly through the outage.
    assert_eq!(rig.report_age(), "10 minutes old");
    // Recovery: live again, said once as the game always has, and nothing
    // else about the outage.
    rig.us.set(Ok(reading("Light Rain")));
    rig.advance(61.0);
    rig.run();
    assert_eq!(rig.source(), "live");
    assert_eq!(rig.heard("Live weather ready"), 1, "{:#?}", rig.said);
    assert_eq!(rig.heard(FAILED), 1);
}

#[test]
fn a_held_reading_keeps_its_last_known_wording_through_a_failed_check() {
    let mut rig = LiveRig::start("Bellingham", "Abbotsford");
    rig.us.fail();
    rig.advance(5.0 * 60.0);
    rig.run();
    let lead = rig
        .harness
        .with_drive(|d, _| d.trip.weather.report_lead(true));
    assert!(
        lead.starts_with("Last-known live weather: ") && lead.ends_with(FAILED),
        "{lead}"
    );
}

#[test]
fn the_first_cell_past_the_border_is_looked_up_on_its_own_side() {
    // The bake starts a state at the first route point past the line, which
    // can still be on the far side of the 49th parallel: southbound the
    // first Washington cell used to ask the Weather Service about a point in
    // British Columbia, and every check there answered 404.
    for (origin, destination, north_of_line) in [
        ("Abbotsford", "Bellingham", false),
        ("Bellingham", "Abbotsford", true),
    ] {
        let mut rig = LiveRig::start(origin, destination);
        let mile = rig.border_mile();
        let (key, lat, _) = rig.harness.with_drive(|d, _| {
            d.trip.position_mi = mile + 0.1;
            d.trip.weather_location().expect("a weather point")
        });
        assert_eq!(
            lat > 49.0,
            north_of_line,
            "{origin} to {destination}: {key} at {lat}"
        );
    }
}
