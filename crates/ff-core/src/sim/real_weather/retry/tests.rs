//! The retry inside one check, over a scripted transport and a fake clock
//! whose sleep moves it.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use super::*;
use crate::sim::real_traffic::{TransportError, TransportFault};

/// Answers each GET with the next scripted reply, and charges each one
/// `cost_s` on the fake clock.
struct Scripted {
    replies: Mutex<VecDeque<Result<Value, TransportError>>>,
    calls: Mutex<usize>,
    clock: Arc<Mutex<f64>>,
    cost_s: f64,
}

impl Scripted {
    fn new(clock: &Arc<Mutex<f64>>, replies: Vec<Result<Value, TransportError>>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            calls: Mutex::new(0),
            clock: Arc::clone(clock),
            cost_s: 0.1,
        }
    }

    fn calls(&self) -> usize {
        *self.calls.lock().unwrap()
    }
}

impl HttpTransport for Scripted {
    fn get(&self, _: &str, _: &[(&str, &str)], _: f64) -> Result<Vec<u8>, TransportError> {
        *self.calls.lock().unwrap() += 1;
        *self.clock.lock().unwrap() += self.cost_s;
        let reply = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Err(TransportError::new("nothing scripted")));
        reply.map(|doc| serde_json::to_vec(&doc).unwrap())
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

/// A policy on the fake clock; every sleep is recorded and moves the clock.
fn policy(clock: &Arc<Mutex<f64>>) -> (RetryPolicy, Arc<Mutex<Vec<f64>>>) {
    let slept = Arc::new(Mutex::new(Vec::new()));
    let read = Arc::clone(clock);
    let moved = Arc::clone(clock);
    let log = Arc::clone(&slept);
    (
        RetryPolicy {
            clock: Arc::new(move || *read.lock().unwrap()),
            sleep: Arc::new(move |s| {
                log.lock().unwrap().push(s);
                *moved.lock().unwrap() += s;
            }),
        },
        slept,
    )
}

fn get(transport: &Scripted, policy: &RetryPolicy) -> Result<Value, TransportError> {
    get_json(
        transport,
        policy,
        "NWS",
        "points lookup",
        "https://x/p",
        &[],
        8.0,
    )
}

fn timeout() -> Result<Value, TransportError> {
    Err(TransportError::network("The connection timed out."))
}

fn status(code: u16) -> Result<Value, TransportError> {
    Err(TransportError::status(
        code,
        format!("The server answered with error {code}."),
    ))
}

#[test]
fn which_faults_are_worth_another_try() {
    for code in [408, 429, 500, 502, 503, 504] {
        assert!(status(code).unwrap_err().worth_retrying(), "{code}");
    }
    for code in [400, 401, 403, 404, 410] {
        assert!(!status(code).unwrap_err().worth_retrying(), "{code}");
    }
    assert!(timeout().unwrap_err().worth_retrying());
    assert!(!TransportError::new("invalid JSON").worth_retrying());
}

#[test]
fn one_timeout_then_an_answer_is_an_answer() {
    let clock = Arc::new(Mutex::new(0.0));
    let transport = Scripted::new(&clock, vec![timeout(), Ok(json!({"ok": 1}))]);
    let (policy, slept) = policy(&clock);
    let scope = CheckScope::begin();
    assert_eq!(get(&transport, &policy).unwrap(), json!({"ok": 1}));
    let record = scope.finish();
    assert_eq!(transport.calls(), 2);
    assert_eq!(*slept.lock().unwrap(), vec![BACKOFF_S[0]]);
    assert_eq!(record.retries, 1);
    assert_eq!(record.server_wait_s, None);
}

#[test]
fn a_fault_on_every_try_gives_up_after_the_last() {
    let clock = Arc::new(Mutex::new(0.0));
    let transport = Scripted::new(&clock, vec![status(503), status(500), status(502)]);
    let (policy, slept) = policy(&clock);
    let scope = CheckScope::begin();
    let error = get(&transport, &policy).unwrap_err();
    assert_eq!(error.fault, TransportFault::Status(502));
    assert_eq!(transport.calls(), REQUEST_TRIES as usize);
    assert_eq!(*slept.lock().unwrap(), BACKOFF_S.to_vec());
    assert_eq!(scope.finish().retries, 2);
}

#[test]
fn a_404_is_not_asked_again() {
    let clock = Arc::new(Mutex::new(0.0));
    let transport = Scripted::new(&clock, vec![status(404), Ok(json!({}))]);
    let (policy, slept) = policy(&clock);
    assert!(get(&transport, &policy).is_err());
    assert_eq!(transport.calls(), 1);
    assert!(slept.lock().unwrap().is_empty());
}

#[test]
fn a_400_and_a_bad_document_are_not_asked_again() {
    let clock = Arc::new(Mutex::new(0.0));
    let transport = Scripted::new(
        &clock,
        vec![status(400), Err(TransportError::new("invalid JSON: eof"))],
    );
    let (policy, _) = policy(&clock);
    assert!(get(&transport, &policy).is_err());
    assert!(get(&transport, &policy).is_err());
    assert_eq!(transport.calls(), 2);
}

#[test]
fn a_short_retry_after_is_waited_out() {
    let clock = Arc::new(Mutex::new(0.0));
    let throttled = status(429).map_err(|e| e.with_retry_after(Some(7)));
    let transport = Scripted::new(&clock, vec![throttled, Ok(json!({}))]);
    let (policy, slept) = policy(&clock);
    assert!(get(&transport, &policy).is_ok());
    assert_eq!(*slept.lock().unwrap(), vec![7.0]);
}

#[test]
fn a_retry_after_past_the_cap_ends_the_check_and_is_recorded() {
    let clock = Arc::new(Mutex::new(0.0));
    let throttled = status(503).map_err(|e| e.with_retry_after(Some(120)));
    let transport = Scripted::new(&clock, vec![throttled, Ok(json!({}))]);
    let (policy, slept) = policy(&clock);
    let scope = CheckScope::begin();
    assert!(get(&transport, &policy).is_err());
    let record = scope.finish();
    assert_eq!(transport.calls(), 1);
    assert!(slept.lock().unwrap().is_empty());
    assert_eq!(record.server_wait_s, Some(120.0));
    assert_eq!(record.retries, 0);
}

#[test]
fn the_check_budget_stops_a_slow_chain_from_waiting_longer() {
    // Each try takes 20 s before it fails: the second try starts at 22 s,
    // and a third would start past the budget.
    let clock = Arc::new(Mutex::new(0.0));
    let mut transport = Scripted::new(&clock, vec![timeout(), timeout(), Ok(json!({}))]);
    transport.cost_s = 20.0;
    let (policy, slept) = policy(&clock);
    let scope = CheckScope::begin();
    assert!(get(&transport, &policy).is_err());
    assert_eq!(transport.calls(), 2);
    assert_eq!(*slept.lock().unwrap(), vec![BACKOFF_S[0]]);
    assert_eq!(scope.finish().retries, 1);
}

#[test]
fn the_budget_is_the_whole_checks_not_each_requests() {
    // The first link answers after 25 s; the second link's fault then has
    // no time left for a wait.
    let clock = Arc::new(Mutex::new(0.0));
    let mut transport = Scripted::new(&clock, vec![Ok(json!({})), timeout(), Ok(json!({}))]);
    transport.cost_s = 25.0;
    let (policy, slept) = policy(&clock);
    let scope = CheckScope::begin();
    assert!(get(&transport, &policy).is_ok());
    assert!(get(&transport, &policy).is_err());
    drop(scope);
    assert!(slept.lock().unwrap().is_empty());
    assert_eq!(transport.calls(), 2);
}
