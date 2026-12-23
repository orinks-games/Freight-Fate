//! A live weather check rides out a passing fault, says "failed" only when
//! it is true, and never gives up a usable observation (Liam Erven's
//! stream, 2026-12-20: "The latest live weather check failed" near the
//! Canadian border, live again five minutes later).

use super::retry::{RetryPolicy, BACKOFF_S, CHECK_BUDGET_S, REQUEST_TRIES};
use super::*;
use std::collections::VecDeque;
use std::sync::Mutex as StdMutex;

const NOW: f64 = 2_000_000.0;

type Reply = Result<Value, TransportError>;

/// The NWS chain for one point: a points answer, a two-station list and
/// each station's latest observation. A scripted reply for a link (matched
/// by a URL fragment) is used before the healthy answer, one per request.
struct Nws {
    script: StdMutex<Vec<(&'static str, VecDeque<Reply>)>>,
    calls: StdMutex<Vec<String>>,
    observed_at: StdMutex<f64>,
}

impl Nws {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            script: StdMutex::new(Vec::new()),
            calls: StdMutex::new(Vec::new()),
            observed_at: StdMutex::new(NOW - 600.0),
        })
    }

    /// Answer the next `replies` requests for `link` so.
    fn script(&self, link: &'static str, replies: Vec<Reply>) {
        self.script.lock().unwrap().push((link, replies.into()));
    }

    fn calls(&self, link: &str) -> usize {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.contains(link))
            .count()
    }
}

impl HttpTransport for Nws {
    fn get(&self, url: &str, _: &[(&str, &str)], _: f64) -> Result<Vec<u8>, TransportError> {
        self.calls.lock().unwrap().push(url.to_string());
        let scripted = self
            .script
            .lock()
            .unwrap()
            .iter_mut()
            .find(|(link, replies)| url.contains(link) && !replies.is_empty())
            .and_then(|(_, replies)| replies.pop_front());
        let doc = match scripted {
            Some(reply) => reply?,
            None if url.contains("/points/") => {
                serde_json::json!({"properties": {"observationStations": "https://x/stations"}})
            }
            None if url.ends_with("/stations") => serde_json::json!({
                "observationStations": ["https://x/stations/KAAA", "https://x/stations/KBBB"]
            }),
            None => {
                let at = *self.observed_at.lock().unwrap() as i64;
                let stamp = chrono::DateTime::from_timestamp(at, 0)
                    .expect("a time")
                    .to_rfc3339();
                serde_json::json!({"properties": {
                    "textDescription": "Light Rain",
                    "timestamp": stamp,
                    "temperature": {"value": 8.0, "unitCode": "wmoUnit:degC"},
                    "windSpeed": {"value": 10.0, "unitCode": "wmoUnit:km_h-1"},
                    "visibility": {"value": 16000.0, "unitCode": "wmoUnit:m"},
                }})
            }
        };
        Ok(serde_json::to_vec(&doc).unwrap())
    }

    fn post(
        &self,
        _: &str,
        _: &[u8],
        _: &[(&str, &str)],
        _: f64,
    ) -> Result<Vec<u8>, TransportError> {
        Err(TransportError::new("no POST"))
    }
}

fn timeout() -> Reply {
    Err(TransportError::network("The connection timed out. (GET x)"))
}

fn status(code: u16) -> Reply {
    Err(TransportError::status(
        code,
        format!("The server answered with error {code}. (GET x)"),
    ))
}

/// A monotonic clock the test moves, and a retry policy whose sleeps move
/// it too and are recorded.
struct Clocks {
    now: Arc<StdMutex<f64>>,
    slept: Arc<StdMutex<Vec<f64>>>,
}

impl Clocks {
    fn new() -> Self {
        Self {
            now: Arc::new(StdMutex::new(0.0)),
            slept: Arc::new(StdMutex::new(Vec::new())),
        }
    }

    fn clock(&self) -> Clock {
        let now = Arc::clone(&self.now);
        Arc::new(move || *now.lock().unwrap())
    }

    fn policy(&self) -> RetryPolicy {
        let now = Arc::clone(&self.now);
        let slept = Arc::clone(&self.slept);
        RetryPolicy {
            clock: self.clock(),
            sleep: Arc::new(move |s| {
                slept.lock().unwrap().push(s);
                *now.lock().unwrap() += s;
            }),
        }
    }

    fn advance(&self, s: f64) {
        *self.now.lock().unwrap() += s;
    }

    fn slept(&self) -> Vec<f64> {
        self.slept.lock().unwrap().clone()
    }
}

fn provider(nws: &Arc<Nws>, clocks: &Clocks) -> RealWeatherProvider {
    let fetcher = NwsFetcher::new(nws.clone())
        .with_wall_clock(fixed(NOW))
        .with_retry_policy(clocks.policy());
    RealWeatherProvider::new(Arc::new(fetcher).fetch_fn())
        .with_threaded(false)
        .with_clock(clocks.clock())
        .with_wall_clock(fixed(NOW))
}

fn fixed(t: f64) -> Clock {
    Arc::new(move || t)
}

const KEY: &str = "route:bellingham:abbotsford:0:WA";

fn check(p: &RealWeatherProvider) {
    p.request(KEY, 48.75, -122.48);
}

#[test]
fn one_timeout_then_an_answer_is_live_weather_with_no_failure() {
    let nws = Nws::new();
    nws.script("/observations/latest", vec![timeout()]);
    let clocks = Clocks::new();
    let p = provider(&nws, &clocks);
    check(&p);
    assert_eq!(p.get(KEY), Some(WeatherKind::Rain));
    assert!(!p.refresh_failed(KEY));
    assert!(!p.unavailable(KEY));
    assert_eq!(p.check_state(KEY).key(), "answered");
    // The same station was asked again, not walked past.
    assert_eq!(nws.calls("KAAA"), 2);
    assert_eq!(nws.calls("KBBB"), 0);
    assert_eq!(clocks.slept(), vec![BACKOFF_S[0]]);
}

#[test]
fn links_that_answered_are_not_asked_again_by_a_retry() {
    let nws = Nws::new();
    nws.script("/stations", vec![status(503)]);
    let clocks = Clocks::new();
    let p = provider(&nws, &clocks);
    check(&p);
    assert_eq!(p.get(KEY), Some(WeatherKind::Rain));
    assert_eq!(nws.calls("/points/"), 1);
    assert_eq!(nws.calls("x/stations"), 2 + 1); // the list twice, KAAA once
}

#[test]
fn a_check_that_fails_every_try_fails_once_and_waits_the_usual_minute() {
    let nws = Nws::new();
    nws.script("/points/", vec![status(503), status(503), status(503)]);
    let clocks = Clocks::new();
    let p = provider(&nws, &clocks);
    check(&p);
    assert_eq!(nws.calls("/points/"), REQUEST_TRIES as usize);
    assert!(p.refresh_failed(KEY));
    assert!(p.unavailable(KEY));
    assert_eq!(p.check_state(KEY).key(), "failed");
    // No new check inside the minute after the failure.
    clocks.advance(RETRY_AFTER_S - 1.0);
    check(&p);
    assert_eq!(nws.calls("/points/"), REQUEST_TRIES as usize);
    // Then the next check recovers, with no state left over.
    clocks.advance(1.0);
    check(&p);
    assert_eq!(p.get(KEY), Some(WeatherKind::Rain));
    assert!(!p.refresh_failed(KEY));
    assert_eq!(p.check_state(KEY).key(), "answered");
}

#[test]
fn a_404_is_not_retried() {
    let nws = Nws::new();
    nws.script("/points/", vec![status(404)]);
    let clocks = Clocks::new();
    let p = provider(&nws, &clocks);
    check(&p);
    assert_eq!(nws.calls("/points/"), 1);
    assert!(clocks.slept().is_empty());
    assert!(p.refresh_failed(KEY));
}

#[test]
fn a_long_retry_after_is_honoured_by_the_next_check_not_inside_this_one() {
    let nws = Nws::new();
    let throttled = status(503).map_err(|e| e.with_retry_after(Some(300)));
    nws.script("/points/", vec![throttled]);
    let clocks = Clocks::new();
    let p = provider(&nws, &clocks);
    check(&p);
    assert!(clocks.slept().is_empty());
    assert!(p.refresh_failed(KEY));
    clocks.advance(RETRY_AFTER_S);
    check(&p);
    assert_eq!(
        nws.calls("/points/"),
        1,
        "the server asked for five minutes"
    );
    clocks.advance(300.0 - RETRY_AFTER_S);
    check(&p);
    assert_eq!(p.get(KEY), Some(WeatherKind::Rain));
}

#[test]
fn a_failed_refresh_keeps_serving_the_good_observation_with_its_age() {
    let nws = Nws::new();
    let clocks = Clocks::new();
    let p = provider(&nws, &clocks);
    check(&p);
    assert_eq!(p.get(KEY), Some(WeatherKind::Rain));
    // Due for a refresh; every station times out on every try.
    clocks.advance(CACHE_TTL_S);
    nws.script("/observations/latest", (0..6).map(|_| timeout()).collect());
    check(&p);
    assert!(p.refresh_failed(KEY));
    assert_eq!(p.get(KEY), Some(WeatherKind::Rain), "still usable");
    assert!(p.stale(KEY), "and said as last-known");
    assert_eq!(p.observation_age_s(KEY), Some(600.0));
    assert!(!p.unavailable(KEY));
}

#[test]
fn a_slow_dead_service_is_bounded_by_the_check_budget() {
    // Every request takes 12 s to time out: the check asks no more once
    // the budget would pass.
    struct Slow {
        clocks: Arc<StdMutex<f64>>,
        calls: StdMutex<usize>,
    }
    impl HttpTransport for Slow {
        fn get(&self, _: &str, _: &[(&str, &str)], _: f64) -> Result<Vec<u8>, TransportError> {
            *self.calls.lock().unwrap() += 1;
            *self.clocks.lock().unwrap() += 12.0;
            Err(TransportError::network("The connection timed out."))
        }
        fn post(
            &self,
            _: &str,
            _: &[u8],
            _: &[(&str, &str)],
            _: f64,
        ) -> Result<Vec<u8>, TransportError> {
            Err(TransportError::new("no POST"))
        }
    }
    let clocks = Clocks::new();
    let slow = Arc::new(Slow {
        clocks: Arc::clone(&clocks.now),
        calls: StdMutex::new(0),
    });
    let fetcher = NwsFetcher::new(slow.clone())
        .with_wall_clock(fixed(NOW))
        .with_retry_policy(clocks.policy());
    let p = RealWeatherProvider::new(Arc::new(fetcher).fetch_fn())
        .with_threaded(false)
        .with_clock(clocks.clock())
        .with_wall_clock(fixed(NOW));
    check(&p);
    assert!(p.refresh_failed(KEY));
    let spent = *clocks.now.lock().unwrap();
    assert!(spent <= CHECK_BUDGET_S + 12.0, "{spent}");
    assert_eq!(*slow.calls.lock().unwrap(), 2);
}
