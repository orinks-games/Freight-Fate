//! The provider's worker: one live weather check for one request key, run
//! on its own thread (or inline in tests), and what it leaves in the cache
//! and the key's [`LiveCheck`](super::LiveCheck).

use super::check_state::{CheckEvent, CheckNote};
use super::*;

pub(super) fn run_worker(
    ctx: &WorkerContext,
    service: WeatherService,
    city: &str,
    lat: f64,
    lon: f64,
) -> WorkerOutcome {
    let station = RealWeatherProvider::service_identity(service, lat, lon);
    let (fetch, label) = match service {
        WeatherService::UnitedStates => (&ctx.fetch, "NWS"),
        WeatherService::Canada => (ctx.canada_fetch.as_ref().unwrap_or(&ctx.fetch), "ECCC"),
    };
    // The check's retry budget and record, for every request the fetch
    // sends on this thread.
    let scope = retry::CheckScope::begin();
    let fetched = fetch(lat, lon);
    let record = scope.finish();
    match fetched {
        Ok(fetched) => {
            let observed_at = fetched.observed_at.unwrap_or_else(|| (ctx.wall_clock)());
            let age_s = (ctx.wall_clock)() - observed_at;
            if age_s > OUTAGE_HOLD_MAX_AGE_S {
                // NWS answered fine, but the newest observation the station
                // has on offer is older than OUTAGE_HOLD_MAX_AGE_S. This is
                // an expected, routine condition for a dead or parked
                // station -- not a fetch failure -- so it is handled in its
                // own clause, ahead of the generic error handler, and never
                // surfaces as a warning-with-traceback. Fall back like any
                // other miss (any previously cached conditions keep serving
                // for up to STALE_AFTER_S) but treat this as routine, not an
                // error: no traceback, and only one log line per stretch of
                // staleness -- not one every RETRY_AFTER_S until the station
                // catches up.
                let note = lock_unpoisoned(&ctx.inner)
                    .advance(city, CheckEvent::TooOld { now: (ctx.clock)() });
                if note == CheckNote::Quiet {
                    WorkerOutcome::StaleSilent
                } else {
                    let age_min = age_s / 60.0;
                    let limit_min = OUTAGE_HOLD_MAX_AGE_S / 60.0;
                    log::info!(
                        "Real weather for {city}: newest station observation is {age_min:.0} min \
                         old (limit {limit_min:.0} min) -- holding previous conditions until a \
                         newer reading arrives"
                    );
                    WorkerOutcome::StaleLogged
                }
            } else {
                // Past OBSERVATION_MAX_AGE_S (and within the outage hold):
                // served as last-known, noted once per stretch.
                let held = age_s > OBSERVATION_MAX_AGE_S;
                let kind = match service {
                    WeatherService::UnitedStates => {
                        map_condition(&fetched.text, fetched.wind_kmh, fetched.visibility_mi)
                    }
                    WeatherService::Canada => map_condition_canada(
                        &fetched.text,
                        fetched.wind_kmh,
                        fetched.visibility_mi,
                        fetched.temperature_c,
                    ),
                };
                let note = {
                    let mut inner = lock_unpoisoned(&ctx.inner);
                    // A held reading never replaces a newer one already
                    // cached for the same place.
                    let newer_cached = inner.obs_by_station.get(&station).is_some_and(|entry| {
                        entry.observed_at >= observed_at && RealWeatherProvider::usable(ctx, entry)
                    });
                    if !(held && newer_cached) {
                        inner.obs_by_station.insert(
                            station.clone(),
                            CachedObservation {
                                kind,
                                temperature_c: fetched.temperature_c,
                                wind_kmh: fetched.wind_kmh,
                                fetched_at: (ctx.clock)(),
                                observed_at,
                                details: ObservationDetails {
                                    visibility_mi: fetched
                                        .details
                                        .visibility_mi
                                        .or(fetched.visibility_mi),
                                    ..fetched.details.clone()
                                },
                            },
                        );
                    }
                    inner.station_for_key.insert(city.to_string(), station);
                    inner.advance(
                        city,
                        if held {
                            CheckEvent::Held
                        } else {
                            CheckEvent::Answered
                        },
                    )
                };
                let retried = if record.retries > 0 {
                    format!(", after {} retries", record.retries)
                } else {
                    String::new()
                };
                if held {
                    if note == CheckNote::StaleStarted {
                        let age_min = age_s / 60.0;
                        log::info!(
                            "Real weather for {city}: newest station observation is {age_min:.0} \
                             min old -- serving it as last-known live weather ({label} {:?}{retried})",
                            fetched.text
                        );
                    }
                    return WorkerOutcome::Held;
                }
                log::info!(
                    "Real weather for {city}: {} ({label} {:?}, wind {:.0} km/h, temp {}, vis {}{retried})",
                    kind.value(),
                    fetched.text,
                    fetched.wind_kmh,
                    fetched
                        .temperature_c
                        .map(|t| format!("{t:.0}C"))
                        .unwrap_or_else(|| "n/a".to_string()),
                    fetched
                        .visibility_mi
                        .map(|v| format!("{v:.1}mi"))
                        .unwrap_or_else(|| "n/a".to_string()),
                );
                WorkerOutcome::Cached
            }
        }
        Err(err) => {
            let note = lock_unpoisoned(&ctx.inner).advance(
                city,
                CheckEvent::Failed {
                    now: (ctx.clock)(),
                    reason: err.clone(),
                    server_wait_s: record.server_wait_s,
                },
            );
            if note == CheckNote::Quiet {
                WorkerOutcome::FailedSilent
            } else {
                let waited = record
                    .server_wait_s
                    .map(|s| format!(" The server asked for a pause of {s:.0} s."))
                    .unwrap_or_default();
                log::warn!(
                    "Real weather fetch failed for {city} ({label}, after {} retries): {err}{waited}",
                    record.retries
                );
                WorkerOutcome::Failed
            }
        }
    }
}
