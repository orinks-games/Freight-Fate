//! A passing fault on one link of the Canadian chain is asked again, and
//! a link that stays down leaves the rest of the chain to answer.

use super::*;
use crate::sim::real_weather::retry::{CheckScope, RetryPolicy, BACKOFF_S};

/// Fails the first `times` requests whose URL contains `link` with a
/// network fault, then hands every request to the table.
struct Flaky {
    table: Arc<Table>,
    link: &'static str,
    left: StdMutex<usize>,
}

impl Flaky {
    fn new(table: Arc<Table>, link: &'static str, times: usize) -> Arc<Self> {
        Arc::new(Self {
            table,
            link,
            left: StdMutex::new(times),
        })
    }
}

impl HttpTransport for Flaky {
    fn get(&self, url: &str, h: &[(&str, &str)], t: f64) -> Result<Vec<u8>, TransportError> {
        if url.contains(self.link) {
            let mut left = self.left.lock().unwrap();
            if *left > 0 {
                *left -= 1;
                self.table.calls.lock().unwrap().push(url.to_string());
                return Err(TransportError::network("The connection timed out."));
            }
        }
        self.table.get(url, h, t)
    }

    fn post(
        &self,
        u: &str,
        b: &[u8],
        h: &[(&str, &str)],
        t: f64,
    ) -> Result<Vec<u8>, TransportError> {
        self.table.post(u, b, h, t)
    }
}

/// A retry policy that never really sleeps, and the sleeps it was asked for.
fn quick_policy() -> (RetryPolicy, Arc<StdMutex<Vec<f64>>>) {
    let slept = Arc::new(StdMutex::new(Vec::new()));
    let log = Arc::clone(&slept);
    (
        RetryPolicy {
            clock: fixed(0.0),
            sleep: Arc::new(move |s| log.lock().unwrap().push(s)),
        },
        slept,
    )
}

fn count(table: &Table, needle: &str) -> usize {
    table.calls().iter().filter(|c| c.contains(needle)).count()
}

#[test]
fn a_city_page_that_times_out_once_is_asked_again_and_answers() {
    let table = toronto_stations(|_| None);
    let flaky = Flaky::new(table.clone(), "/on-143?", 1);
    let (policy, slept) = quick_policy();
    let fetcher = EcccFetcher::new(flaky)
        .with_wall_clock(fixed(NOW))
        .with_retry_policy(policy);
    let scope = CheckScope::begin();
    let reading = fetcher.default_fetch(43.65, -79.38).expect("read");
    assert_eq!(scope.finish().retries, 1);
    assert_eq!(reading.text, "Light Rain");
    assert_eq!(count(&table, "/on-143?"), 2);
    assert_eq!(*slept.lock().unwrap(), vec![BACKOFF_S[0]]);
    // The site search answered the first time and was not asked again.
    assert_eq!(count(&table, "bbox="), 1);
}

#[test]
fn a_station_list_that_stays_down_leaves_the_city_page_to_answer() {
    let table = toronto_stations(|_| None);
    let flaky = Flaky::new(table.clone(), "swob-stations", 10);
    let (policy, _) = quick_policy();
    let fetcher = EcccFetcher::new(flaky)
        .with_wall_clock(fixed(NOW))
        .with_retry_policy(policy);
    let reading = fetcher.default_fetch(43.65, -79.38).expect("city page");
    assert_eq!(reading.text, "Light Rain");
    assert_eq!(
        reading.details.basis.as_deref(),
        Some("city page read, site on-143")
    );
    assert_eq!(count(&table, "swob-stations"), 3);
}

#[test]
fn a_city_page_that_stays_down_leaves_the_stations_to_answer() {
    let table = toronto_stations(|_| None);
    let flaky = Flaky::new(table.clone(), "/on-143?", 10);
    let (policy, _) = quick_policy();
    let fetcher = EcccFetcher::new(flaky)
        .with_wall_clock(fixed(NOW))
        .with_retry_policy(policy);
    let reading = fetcher.default_fetch(43.65, -79.38).expect("stations");
    assert_eq!(reading.text, "Light Rain");
    assert_eq!(
        reading.details.station.as_deref(),
        Some("Toronto Pearson International")
    );
    assert_eq!(
        reading.details.basis.as_deref(),
        Some("code, station 6158731")
    );
    assert_eq!(count(&table, "/on-143?"), 3);
}

#[test]
fn the_provider_hears_no_failure_from_one_canadian_timeout() {
    let table = toronto_stations(|_| None);
    let flaky = Flaky::new(table.clone(), "msc_id-value=6158731", 1);
    let (policy, _) = quick_policy();
    let fetcher = Arc::new(
        EcccFetcher::new(flaky)
            .with_wall_clock(fixed(NOW))
            .with_retry_policy(policy),
    );
    let provider = RealWeatherProvider::new(Arc::new(|_, _| Err("no US here".to_string())))
        .with_canada_fetch(fetcher.fetch_fn())
        .with_threaded(false)
        .with_clock(fixed(0.0))
        .with_wall_clock(fixed(NOW));
    provider.request_from(WeatherService::Canada, "route:toronto", 43.65, -79.38);
    assert!(!provider.refresh_failed("route:toronto"));
    assert_eq!(provider.check_state("route:toronto").key(), "answered");
    assert!(provider.get("route:toronto").is_some());
}
