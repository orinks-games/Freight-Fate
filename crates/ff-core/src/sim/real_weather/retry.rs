//! Asking again inside one live weather check.
//!
//! A check is a chain of requests: the National Weather Service answers a
//! point, then its station list, then a station's latest observation;
//! Environment Canada answers a site search, a city page, the station list
//! and a station's newest reading. Before this, one failed link failed the
//! whole check, and the player heard "The latest live weather check
//! failed" after a single dropped connection or one 503 in a burst that
//! api.weather.gov clears in a second or two.
//!
//! Now each request that meets a passing fault (a timeout, a reset or
//! refused connection, 408, 429, 500, 502, 503 or 504) is sent again, up
//! to [`REQUEST_TRIES`] times, after a short wait. A link that already
//! answered in this check is not asked again: the retry is per request,
//! and each fetcher keeps what earlier links gave it. A request that
//! cannot succeed (400, 404, a document that does not parse, an unknown
//! host) is not repeated.
//!
//! The waits run on the worker thread, never on the game loop. The whole
//! check is bounded: no wait starts once [`CHECK_BUDGET_S`] would pass. A
//! server that asks for a longer pause than [`RETRY_AFTER_CAP_S`] is not
//! waited out inside the check; the check fails, and the provider's next
//! try comes no sooner than the server asked ([`CheckRecord::server_wait_s`]).
//!
//! The budget and the record live in a per-thread scope that the provider's
//! worker opens around one fetch ([`CheckScope`]). Each check runs on its
//! own worker thread, so the scope is that check's alone.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use super::super::real_traffic::{Clock, HttpTransport, TransportError};
use super::monotonic_clock;

/// The most times one request is sent in one check.
pub const REQUEST_TRIES: u32 = 3;
/// The wait before the second and the third try, in seconds. Short on
/// purpose: api.weather.gov's 500 and 503 bursts and a dropped proxy
/// connection clear in about this long, and a longer fault is the next
/// check's business.
pub const BACKOFF_S: [f64; 2] = [2.0, 5.0];
/// The longest `Retry-After` honoured inside a check, in seconds.
pub const RETRY_AFTER_CAP_S: f64 = 10.0;
/// No wait starts once the check has run this long, in seconds. Measured
/// on 2026-12-22 from a cloud host: every link of both chains answered in
/// under a second (median 0.1 s for the NWS, 0.2 to 0.4 s for Environment
/// Canada, its 278 KB station list included). A whole cold check with one
/// retry on each of its links stays well inside this.
pub const CHECK_BUDGET_S: f64 = 30.0;
/// The longest server-asked pause the provider honours before its next
/// check, in seconds.
pub const SERVER_WAIT_CAP_S: f64 = 15.0 * 60.0;

/// How a retry waits.
pub type Sleep = Arc<dyn Fn(f64) + Send + Sync>;

/// The clock a check's budget reads and the way it waits; tests give both
/// a fake.
#[derive(Clone)]
pub struct RetryPolicy {
    pub clock: Clock,
    pub sleep: Sleep,
}

impl RetryPolicy {
    /// The monotonic clock and a real sleep.
    pub fn real() -> Self {
        Self {
            clock: monotonic_clock(),
            sleep: Arc::new(|seconds| std::thread::sleep(Duration::from_secs_f64(seconds))),
        }
    }
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self::real()
    }
}

/// What one check went through.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CheckRecord {
    /// Requests sent again after a passing fault.
    pub retries: u32,
    /// A pause a server asked for that was longer than the check would
    /// wait, in seconds.
    pub server_wait_s: Option<f64>,
}

#[derive(Default)]
struct ScopeState {
    /// When the check's first request went out, on the policy's clock.
    started: Option<f64>,
    record: CheckRecord,
}

thread_local! {
    static SCOPE: RefCell<Option<ScopeState>> = const { RefCell::new(None) };
}

/// One check's budget and record, open on this thread until finished or
/// dropped.
pub struct CheckScope {
    _not_send: std::marker::PhantomData<*const ()>,
}

impl CheckScope {
    pub fn begin() -> Self {
        SCOPE.with(|scope| *scope.borrow_mut() = Some(ScopeState::default()));
        Self {
            _not_send: std::marker::PhantomData,
        }
    }

    /// Close the scope and hand back what the check went through.
    pub fn finish(self) -> CheckRecord {
        SCOPE
            .with(|scope| scope.borrow_mut().take())
            .map(|state| state.record)
            .unwrap_or_default()
    }
}

impl Drop for CheckScope {
    fn drop(&mut self) {
        SCOPE.with(|scope| scope.borrow_mut().take());
    }
}

/// When this thread's check started, starting it now if this is its first
/// request. Outside a scope, `fallback` (this request's own start).
fn check_started(now: f64, fallback: f64) -> f64 {
    SCOPE.with(|scope| match scope.borrow_mut().as_mut() {
        Some(state) => *state.started.get_or_insert(now),
        None => fallback,
    })
}

fn note(update: impl FnOnce(&mut CheckRecord)) {
    SCOPE.with(|scope| {
        if let Some(state) = scope.borrow_mut().as_mut() {
            update(&mut state.record);
        }
    });
}

/// GET a JSON document, asking again after a passing fault within the
/// rules above. `service` and `link` name the request in the log ("NWS",
/// "station list").
pub fn get_json(
    transport: &dyn HttpTransport,
    policy: &RetryPolicy,
    service: &str,
    link: &str,
    url: &str,
    headers: &[(&str, &str)],
    timeout_s: f64,
) -> Result<Value, TransportError> {
    let first = (policy.clock)();
    let started = check_started(first, first);
    let mut tried = 0;
    loop {
        tried += 1;
        let error = match transport.get_json(url, headers, timeout_s) {
            Ok(doc) => return Ok(doc),
            Err(error) => error,
        };
        if !error.worth_retrying() || tried >= REQUEST_TRIES {
            if tried > 1 || error.worth_retrying() {
                log::info!(
                    "Live weather {service} {link}: try {tried} failed, giving up: {}",
                    error.message
                );
            }
            return Err(error);
        }
        let backoff = BACKOFF_S[(tried as usize - 1).min(BACKOFF_S.len() - 1)];
        let asked = error.retry_after_s.map(|s| s as f64);
        if let Some(asked) = asked.filter(|asked| *asked > RETRY_AFTER_CAP_S) {
            log::info!(
                "Live weather {service} {link}: try {tried} failed and the server asked for \
                 {asked:.0} s, longer than a check waits: {}",
                error.message
            );
            note(|record| {
                record.server_wait_s = Some(record.server_wait_s.unwrap_or(0.0).max(asked));
            });
            return Err(error);
        }
        let wait = asked.map_or(backoff, |asked| asked.max(backoff));
        let elapsed = (policy.clock)() - started;
        if elapsed + wait > CHECK_BUDGET_S {
            log::info!(
                "Live weather {service} {link}: try {tried} failed and the check has run \
                 {elapsed:.0} s, no time to ask again: {}",
                error.message
            );
            return Err(error);
        }
        log::info!(
            "Live weather {service} {link}: try {tried} failed, asking again in {wait:.0} s: {}",
            error.message
        );
        note(|record| record.retries += 1);
        (policy.sleep)(wait);
    }
}

#[cfg(test)]
mod tests;
