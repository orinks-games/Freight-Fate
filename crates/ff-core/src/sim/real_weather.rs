//! Real-world weather via the U.S. National Weather Service API
//! (https://api.weather.gov).
//!
//! The NWS API is a free, public government service that needs no API key (it
//! only asks for an identifying `User-Agent`). The provider resolves a city's
//! nearest observation station once, then fetches the latest observation in a
//! background thread and caches it, so the game loop never blocks on the network.
//! When a fetch fails or hasn't landed yet, callers get `None` and the simulated
//! weather carries on -- the game works identically offline.
//!
//! The NWS only covers the United States and its territories; Canadian places
//! go to Environment Canada instead (`real_weather_canada`), and the game's
//! data picks which (`WeatherService`, `request_from`). Each observation's free-text condition (e.g. "Mostly Cloudy",
//! "Light Rain", "Fog") is mapped onto the game's [`WeatherKind`] conditions.
//! Because the NWS reports "Fog/Mist" or "Haze" for anything under about 7 miles
//! of visibility -- ordinary muggy summer air -- the fog mapping is gated on the
//! station's measured visibility, so only genuinely low visibility becomes the
//! game's fog.
//!
//! Port of `freight_fate/sim/real_weather.py`. The network rides the
//! [`HttpTransport`] seam from `real_traffic` (through [`NwsFetcher`], the
//! `_default_fetch` machinery); tests inject a `fetch` closure exactly as the
//! Python tests did, plus the monotonic and wall clocks.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;

use serde_json::Value;

use super::real_traffic::{
    haversine_distance, lock_unpoisoned, wall_clock, Clock, HttpTransport, TransportError,
};
use super::real_traffic_parsers::pyval::py_str;
use crate::pyfmt::{py_str_float, round_py_n};

pub use super::weather::{WeatherKind, WeatherProvider};
pub use super::weather_report::ObservationDetails;
pub use super::weather_service::WeatherService;

use super::real_weather_canada::{map_condition_canada, EcccFetcher};
pub use check_state::{CheckEnd, CheckEvent, CheckNote, LiveCheck};
pub use retry::RetryPolicy;

pub const API_ROOT: &str = "https://api.weather.gov";
/// NWS asks every client to identify itself; a contact URL is recommended.
pub const USER_AGENT: &str = "FreightFate/1.1 (accessible trucking game; https://orinks.net)";
pub const FETCH_TIMEOUT_S: f64 = 8.0;
/// Refresh every 5 min -- about as fast as api.weather.gov's own response cache
/// turns over, and quick enough to catch off-schedule SPECI observations.
pub const CACHE_TTL_S: f64 = 5.0 * 60.0;
/// keep serving cached data this long if refreshes fail
pub const STALE_AFTER_S: f64 = 30.0 * 60.0;
/// NWS stations file routine METAR observations once an hour (off-schedule
/// SPECIs are the exception), and dissemination adds minutes on top, so the
/// newest observation a healthy station offers is 30-60 minutes old for most
/// of every hour. That is what "current conditions" means; rejecting it as
/// stale pushed players onto simulated fallback weather for no reason. Only
/// an observation well past the hourly cycle -- a dead or parked station --
/// is unusable.
pub const OBSERVATION_MAX_AGE_S: f64 = 2.0 * 60.0 * 60.0;
/// An observation older than [`OBSERVATION_MAX_AGE_S`] but within this is
/// served as last-known live weather rather than dropped for simulated
/// weather. On 2026-10-19 every station along a tester's route in South
/// Carolina, Georgia and Alabama sat on the same reading for 40 minutes, its
/// age climbing from 123 to 162 minutes, then all of them updated at once:
/// an NWS observation outage. The game swapped clear skies for simulated
/// thunderstorms and fog while another NWS app kept showing the old
/// reading. A real sky a few hours old is closer to the truth than an
/// invented one, and the player hears it as last-known, with its age on the
/// Weather app. Past this, a reading is too old to stand for now.
pub const OUTAGE_HOLD_MAX_AGE_S: f64 = 6.0 * 60.0 * 60.0;
/// wait before retrying a failed city
pub const RETRY_AFTER_S: f64 = 60.0;
pub const STRONG_WIND_KMH: f64 = 38.0;
/// The game's fog is a sub-half-mile, 40-mph event with fog horns, but NWS
/// stations report "Fog/Mist" (METAR mist) or "Haze" for any visibility under
/// about 7 miles -- conditions that can blanket a whole region for hours on a
/// humid night. Only a measured visibility below this maps to the game's fog;
/// hazier-but-drivable air reads as cloudy instead.
pub const FOG_VISIBILITY_MI: f64 = 2.0;

/// Keyword groups for mapping NWS condition text onto game weather. Checked in
/// priority order: the first group whose keyword appears in the text wins, so
/// precipitation and storms beat plain cloud cover. NWS phrases are title-cased
/// (e.g. "Chance Light Rain", "Patchy Fog"); matching is case-insensitive.
const CONDITION_RULES: &[(WeatherKind, &[&str])] = &[
    (
        WeatherKind::Thunderstorm,
        &["thunder", "t-storm", "tstorm", "squall"],
    ),
    // Glaze conditions before snow and rain: "Freezing Rain" must land on ice,
    // not match the plain rain group below.
    (
        WeatherKind::Ice,
        &["freezing", "sleet", "ice", "icy", "glaze"],
    ),
    (
        WeatherKind::Snow,
        &["snow", "flurr", "blizzard", "wintry", "frost"],
    ),
    (WeatherKind::HeavyRain, &["heavy rain", "heavy shower"]),
    (WeatherKind::Rain, &["rain", "shower", "drizzle", "spray"]),
    (
        WeatherKind::Fog,
        &["fog", "mist", "haze", "smoke", "ash", "dust", "sand"],
    ),
    (WeatherKind::Wind, &["wind", "breez", "blust", "gale"]),
    (WeatherKind::Cloudy, &["cloud", "overcast"]),
    (WeatherKind::Clear, &["clear", "sunny", "fair", "sun"]),
];

/// Map an NWS condition phrase (plus wind and visibility) to a game condition.
///
/// Unrecognized or empty text falls back to cloudy -- a safe neutral that the
/// next fetch can refine. A fog-family phrase only becomes fog when the
/// station's measured visibility is genuinely low (below
/// [`FOG_VISIBILITY_MI`]); with no measurement the text is trusted as-is.
/// Strong wind promotes an otherwise clear or cloudy sky to high winds, but
/// never overrides precipitation.
pub fn map_condition(text: &str, wind_kmh: f64, visibility_mi: Option<f64>) -> WeatherKind {
    let lowered = text.to_lowercase();
    let mut kind = WeatherKind::Cloudy;
    for (candidate, keywords) in CONDITION_RULES {
        if keywords.iter().any(|word| lowered.contains(word)) {
            kind = *candidate;
            break;
        }
    }
    if kind == WeatherKind::Fog && visibility_mi.is_some_and(|v| v >= FOG_VISIBILITY_MI) {
        kind = WeatherKind::Cloudy;
    }
    if matches!(kind, WeatherKind::Clear | WeatherKind::Cloudy) && wind_kmh >= STRONG_WIND_KMH {
        return WeatherKind::Wind;
    }
    kind
}

/// What a fetch hands back: the Python `(text, wind_kmh, temp_c,
/// visibility_mi[, observed_at])` tuple. `observed_at` is `None` when the
/// fetch carried no timestamp (the worker then treats it as now).
/// `Default` lets a reader that measures more fill only what it has.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Observation {
    pub text: String,
    pub wind_kmh: f64,
    pub temperature_c: Option<f64>,
    pub visibility_mi: Option<f64>,
    pub observed_at: Option<f64>,
    /// What else the station measured, for the Weather app.
    pub details: ObservationDetails,
}

impl Observation {
    /// The four-tuple form (no observation time).
    pub fn new(
        text: &str,
        wind_kmh: f64,
        temperature_c: Option<f64>,
        visibility_mi: Option<f64>,
    ) -> Self {
        Self {
            text: text.to_string(),
            wind_kmh,
            temperature_c,
            visibility_mi,
            observed_at: None,
            details: ObservationDetails::default(),
        }
    }

    /// The five-tuple form, with the station's observation time.
    pub fn observed_at(mut self, observed_at: f64) -> Self {
        self.observed_at = Some(observed_at);
        self
    }
}

/// `fetch(lat, lon)`: the injectable fetch; `Err` is any exception the
/// Python fetch raised (network failure, a bad document).
pub type FetchFn = Arc<dyn Fn(f64, f64) -> Result<Observation, String> + Send + Sync>;

/// Resolving a city's nearby observation stations is stable, so cache the list
/// across refreshes (keyed by coarse coordinates) to avoid repeating the two
/// lookups. The pick records which of them last answered with a FRESH
/// observation: the nearest station is not always a live one -- a dead or
/// parked station pinned one I-90 cell to simulated fallback for a whole
/// session (2026-08-12 manual playtest) -- so fetches walk past stale stations
/// instead of trusting index zero forever.
pub const STATION_WALK_LIMIT: usize = 3;

/// At most this many NWS fetches run at once, across every provider in
/// the process. Route planning asks for every city on every offered route
/// at once, one worker thread each, and each fetch is up to five requests:
/// dozens of simultaneous calls from one client, the burst api.weather.gov
/// throttles. The rest wait their turn; the game loop never waits.
pub const MAX_CONCURRENT_FETCHES: usize = 3;

static FETCH_SLOTS: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

/// One of the [`MAX_CONCURRENT_FETCHES`] slots, held for a whole fetch and
/// handed back on drop.
pub(crate) struct FetchSlot;

impl FetchSlot {
    pub(crate) fn acquire() -> Self {
        let (count, freed) = &FETCH_SLOTS;
        let mut busy = lock_unpoisoned(count);
        while *busy >= MAX_CONCURRENT_FETCHES {
            busy = freed.wait(busy).unwrap_or_else(|p| p.into_inner());
        }
        *busy += 1;
        FetchSlot
    }

    /// Fetches in flight right now (a test aid).
    #[cfg(test)]
    fn in_use() -> usize {
        *lock_unpoisoned(&FETCH_SLOTS.0)
    }
}

impl Drop for FetchSlot {
    fn drop(&mut self) {
        let (count, freed) = &FETCH_SLOTS;
        let mut busy = lock_unpoisoned(count);
        *busy = busy.saturating_sub(1);
        freed.notify_one();
    }
}

/// The `_default_fetch` machinery: NWS discovery chain, station cache and
/// the fresh-station pick, over an injected transport. (The Python kept the
/// two caches module-global; here they live on the fetcher, which the game
/// holds once.)
pub struct NwsFetcher {
    transport: Arc<dyn HttpTransport>,
    wall_clock: Clock,
    retry: RetryPolicy,
    station_cache: Mutex<HashMap<String, Vec<String>>>,
    station_pick: Mutex<HashMap<String, usize>>,
}

impl NwsFetcher {
    pub fn new(transport: Arc<dyn HttpTransport>) -> Self {
        Self {
            transport,
            wall_clock: wall_clock(),
            retry: RetryPolicy::real(),
            station_cache: Mutex::new(HashMap::new()),
            station_pick: Mutex::new(HashMap::new()),
        }
    }

    /// Replace the wall clock the freshness walk reads (`time.time()`).
    pub fn with_wall_clock(mut self, clock: Clock) -> Self {
        self.wall_clock = clock;
        self
    }

    /// Replace the clock and the sleep a retry inside a check uses.
    pub fn with_retry_policy(mut self, policy: RetryPolicy) -> Self {
        self.retry = policy;
        self
    }

    /// Wrap the fetcher as the provider's `fetch` callable.
    pub fn fetch_fn(self: Arc<Self>) -> FetchFn {
        Arc::new(move |lat, lon| self.default_fetch(lat, lon))
    }

    /// Fetch and decode a JSON document from the NWS API, asking again
    /// after a passing fault ([`retry`]). `link` names the request in the
    /// log. Errors on failure.
    pub fn get_json(&self, link: &str, url: &str) -> Result<Value, TransportError> {
        retry::get_json(
            self.transport.as_ref(),
            &self.retry,
            "NWS",
            link,
            url,
            &[
                ("User-Agent", USER_AGENT),
                ("Accept", "application/geo+json"),
            ],
            FETCH_TIMEOUT_S,
        )
    }

    /// `(round(lat, 2), round(lon, 2))` as the cache key.
    fn coarse_key(lat: f64, lon: f64) -> String {
        format!(
            "{},{}",
            py_str_float(round_py_n(lat, 2)),
            py_str_float(round_py_n(lon, 2))
        )
    }

    /// The `/points/{lat},{lon}` path NWS serves without a redirect: four
    /// decimals at most and no trailing zeros. `41.8800,-87.6300` answers
    /// 301 to `41.88,-87.63`, an extra round trip inside the same request
    /// deadline on every first lookup.
    pub fn point_path(lat: f64, lon: f64) -> String {
        format!(
            "{},{}",
            py_str_float(round_py_n(lat, 4)),
            py_str_float(round_py_n(lon, 4))
        )
    }

    /// Return 'latest observation' URLs for the stations nearest a point,
    /// nearest first, capped at [`STATION_WALK_LIMIT`].
    ///
    /// Walks the NWS discovery chain: `/points` yields the station list URL, and
    /// that list yields the stations. The result is cached per location.
    pub fn resolve_station_urls(&self, lat: f64, lon: f64) -> Result<Vec<String>, String> {
        let key = Self::coarse_key(lat, lon);
        if let Some(cached) = lock_unpoisoned(&self.station_cache).get(&key) {
            return Ok(cached.clone());
        }
        let point = self
            .get_json(
                "points lookup",
                &format!("{API_ROOT}/points/{}", Self::point_path(lat, lon)),
            )
            .map_err(|e| format!("points lookup: {}", e.message))?;
        let stations_url = point
            .pointer("/properties/observationStations")
            .filter(|v| !v.is_null())
            .map(py_str)
            .ok_or("point has no observationStations")?;
        let stations = self
            .get_json("station list", &stations_url)
            .map_err(|e| format!("station list: {}", e.message))?;
        let station_urls: Vec<String> = stations
            .get("observationStations")
            .and_then(Value::as_array)
            .map(|urls| urls.iter().map(py_str).collect())
            .unwrap_or_default();
        if station_urls.is_empty() {
            return Err(format!("no observation stations near {lat:.4},{lon:.4}"));
        }
        let urls: Vec<String> = station_urls
            .iter()
            .take(STATION_WALK_LIMIT)
            .map(|u| format!("{u}/observations/latest"))
            .collect();
        lock_unpoisoned(&self.station_cache).insert(key, urls.clone());
        Ok(urls)
    }

    /// Fetch (condition, wind, temperature, visibility, observation time)
    /// from NWS, from the nearest station with a FRESH observation.
    ///
    /// Stations die and park: the nearest one can sit on a reading days old
    /// while the next one over reports on the hour. The walk tries the station
    /// that last answered fresh first, then the others in distance order, and
    /// returns the first fresh observation. If every station within the walk
    /// limit is stale, the freshest of them is returned and the caller's stale
    /// handling takes over. Temperature and visibility are None when the
    /// station reports no current value. A station that fails outright is
    /// walked past too: NWS answers 404 for a station with no current
    /// observation (Casa Grande's KCGZ, 2026-09-24, while KA39 and KCHD next
    /// door reported), and one such station used to end the whole walk.
    /// Errors only when no station in the walk answered.
    pub fn default_fetch(&self, lat: f64, lon: f64) -> Result<Observation, String> {
        let _slot = FetchSlot::acquire();
        let key = Self::coarse_key(lat, lon);
        let urls = self.resolve_station_urls(lat, lon)?;
        let preferred = lock_unpoisoned(&self.station_pick)
            .get(&key)
            .copied()
            .unwrap_or(0);
        let order: Vec<usize> = std::iter::once(preferred)
            .chain((0..urls.len()).filter(|i| *i != preferred))
            .collect();
        let now = (self.wall_clock)();
        let mut freshest: Option<(f64, Observation)> = None;
        let mut errors: Vec<String> = Vec::new();
        for i in order {
            let Some(url) = urls.get(i) else {
                continue;
            };
            let fetched = self
                .get_json(&format!("station {}", station_name(url)), url)
                .map_err(|e| e.message);
            let parsed = match fetched.and_then(|doc| {
                let mut parsed = parse_observation(&doc)?;
                parsed.details.station_distance_mi = parse::station_position(&doc)
                    .map(|(s_lat, s_lon)| haversine_distance(lat, lon, s_lat, s_lon));
                Ok(parsed)
            }) {
                Ok(parsed) => parsed,
                Err(error) => {
                    errors.push(format!("{}: {error}", station_name(url)));
                    continue;
                }
            };
            // No timestamp reads as current: the worker treats it as now.
            let age_s = parsed.observed_at.map(|observed| now - observed);
            if age_s.is_none_or(|age| age <= OBSERVATION_MAX_AGE_S) {
                lock_unpoisoned(&self.station_pick).insert(key, i);
                return Ok(parsed);
            }
            let age = age_s.unwrap_or(0.0);
            if freshest.as_ref().is_none_or(|(best, _)| age < *best) {
                freshest = Some((age, parsed));
            }
        }
        freshest.map(|(_, parsed)| parsed).ok_or_else(|| {
            if errors.is_empty() {
                "no station answered".to_string()
            } else {
                format!("every station failed: {}", errors.join("; "))
            }
        })
    }
}

/// The station id out of an `/observations/latest` URL, for the log
/// (`.../stations/KDEN/observations/latest` is `KDEN`).
fn station_name(url: &str) -> &str {
    url.trim_end_matches("/observations/latest")
        .rsplit('/')
        .next()
        .unwrap_or(url)
}

#[derive(Debug, Clone, PartialEq)]
struct CachedObservation {
    kind: WeatherKind,
    temperature_c: Option<f64>,
    wind_kmh: f64,
    fetched_at: f64,
    observed_at: f64,
    details: ObservationDetails,
}

#[derive(Default)]
struct Inner {
    // Observations belong to stations, not to request keys: the city menu
    // warms "city:denver", the trip then asks for "route:denver:x:0", and
    // both are the same place. Observations are cached per station
    // identity (the same coordinate rounding the station-URL cache uses)
    // with request keys as aliases, so same-place keys share one fetch.
    obs_by_station: HashMap<String, CachedObservation>,
    station_for_key: HashMap<String, String>,
    // Where each request key's checks stand: running or not, and how the
    // last one ended (which also decides what is logged once per stretch).
    checks: HashMap<String, LiveCheck>,
}

impl Inner {
    fn check(&self, city: &str) -> LiveCheck {
        self.checks.get(city).cloned().unwrap_or_default()
    }

    /// Move a key's check by `event`; what to log about it.
    fn advance(&mut self, city: &str, event: CheckEvent) -> CheckNote {
        let (state, note) = self.check(city).next(event);
        self.checks.insert(city.to_string(), state);
        note
    }
}

/// How one worker run ended. The Python `_worker` returns nothing; this
/// lets tests count the "logged once per stretch" behaviour without a log
/// capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerOutcome {
    /// A fresh observation landed in the cache.
    Cached,
    /// NWS answered with an observation past [`OBSERVATION_MAX_AGE_S`] but
    /// within [`OUTAGE_HOLD_MAX_AGE_S`]; it serves as last-known live
    /// weather.
    Held,
    /// NWS answered with an observation older than the cutoff; this run
    /// wrote the once-per-stretch note.
    StaleLogged,
    /// Same, but the stretch was already noted.
    StaleSilent,
    /// The fetch failed (network, bad document); this run logged why.
    Failed,
    /// Failed again for the reason already logged this stretch.
    FailedSilent,
}

/// Everything a worker needs, cloneable onto a thread.
#[derive(Clone)]
struct WorkerContext {
    inner: Arc<Mutex<Inner>>,
    fetch: FetchFn,
    /// The Environment Canada fetch; tests that set none use `fetch` for
    /// both services.
    canada_fetch: Option<FetchFn>,
    clock: Clock,
    wall_clock: Clock,
}

/// Cached, non-blocking source of real current weather per city.
///
/// `request(city, lat, lon)` kicks off a background fetch if needed;
/// `get(city)` returns the last known [`WeatherKind`] or `None`.
/// A custom `fetch` callable is injected for tests (and the NWS one for the
/// game, see [`NwsFetcher::fetch_fn`]).
pub struct RealWeatherProvider {
    ctx: WorkerContext,
    threaded: bool,
    workers: Mutex<Vec<JoinHandle<()>>>,
}

/// `time.monotonic()`: seconds since an arbitrary origin, never going back.
pub fn monotonic_clock() -> Clock {
    let start = Instant::now();
    Arc::new(move || start.elapsed().as_secs_f64())
}

impl RealWeatherProvider {
    /// A provider over `fetch`, with the monotonic and wall clocks and
    /// background threads (the Python defaults).
    pub fn new(fetch: FetchFn) -> Self {
        Self {
            ctx: WorkerContext {
                inner: Arc::new(Mutex::new(Inner::default())),
                fetch,
                canada_fetch: None,
                clock: monotonic_clock(),
                wall_clock: wall_clock(),
            },
            threaded: true,
            workers: Mutex::new(Vec::new()),
        }
    }

    /// The NWS fetch over the given transport, for the United States only.
    pub fn with_nws(transport: Arc<dyn HttpTransport>) -> Self {
        Self::new(Arc::new(NwsFetcher::new(transport)).fetch_fn())
    }

    /// The game's provider: the NWS fetch for the United States and the
    /// Environment Canada fetch for Canada, over one transport.
    pub fn live(transport: Arc<dyn HttpTransport>) -> Self {
        Self::with_nws(Arc::clone(&transport))
            .with_canada_fetch(
                Arc::new(
                    EcccFetcher::new(transport)
                        .with_station_list(super::real_weather_canada::stations::session_station_list()),
                )
                .fetch_fn(),
            )
    }

    /// Replace the Environment Canada fetch.
    pub fn with_canada_fetch(mut self, fetch: FetchFn) -> Self {
        self.ctx.canada_fetch = Some(fetch);
        self
    }

    /// Replace the refresh-cadence clock (`time.monotonic()`).
    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.ctx.clock = clock;
        self
    }

    /// Replace the observation-age clock (`time.time()`).
    pub fn with_wall_clock(mut self, clock: Clock) -> Self {
        self.ctx.wall_clock = clock;
        self
    }

    /// Run workers on a `std::thread` (true, the Python shape) or inline on
    /// the calling thread (false -- the tests' `SyncProvider`).
    pub fn with_threaded(mut self, threaded: bool) -> Self {
        self.threaded = threaded;
        self
    }

    /// Wait for every worker spawned so far (a test aid).
    pub fn join_background(&self) {
        let handles: Vec<JoinHandle<()>> = lock_unpoisoned(&self.workers).drain(..).collect();
        for handle in handles {
            let _ = handle.join();
        }
    }

    pub fn station_identity(lat: f64, lon: f64) -> String {
        format!(
            "{},{}",
            py_str_float(round_py_n(lat, 2)),
            py_str_float(round_py_n(lon, 2))
        )
    }

    /// The cache identity of a place for a service: the NWS keeps the bare
    /// rounded coordinates it always had; Environment Canada's are prefixed,
    /// so a reading is never served under the other service.
    pub fn service_identity(service: WeatherService, lat: f64, lon: f64) -> String {
        match service {
            WeatherService::UnitedStates => Self::station_identity(lat, lon),
            WeatherService::Canada => format!("ca:{}", Self::station_identity(lat, lon)),
        }
    }

    fn usable(ctx: &WorkerContext, entry: &CachedObservation) -> bool {
        (ctx.clock)() - entry.fetched_at <= STALE_AFTER_S
            && (ctx.wall_clock)() - entry.observed_at <= OUTAGE_HOLD_MAX_AGE_S
    }

    /// The aliased station observation for a request key. Caller holds
    /// the lock.
    fn entry_for<'a>(inner: &'a Inner, city: &str) -> Option<&'a CachedObservation> {
        let station = inner.station_for_key.get(city)?;
        inner.obs_by_station.get(station)
    }

    pub fn get(&self, city: &str) -> Option<WeatherKind> {
        let inner = lock_unpoisoned(&self.ctx.inner);
        let entry = Self::entry_for(&inner, city)?;
        if !Self::usable(&self.ctx, entry) {
            return None;
        }
        Some(entry.kind)
    }

    /// The last real observed temperature in Celsius, or None when there is
    /// no fresh reading -- still loading, offline, too stale, or the station
    /// omitted it. Callers fall back to the seasonal model on None.
    pub fn get_temperature(&self, city: &str) -> Option<f64> {
        let inner = lock_unpoisoned(&self.ctx.inner);
        let entry = Self::entry_for(&inner, city)?;
        if !Self::usable(&self.ctx, entry) {
            return None;
        }
        entry.temperature_c
    }

    /// The cached station's sustained wind in km/h.
    pub fn get_wind_kmh(&self, city: &str) -> Option<f64> {
        let inner = lock_unpoisoned(&self.ctx.inner);
        let entry = Self::entry_for(&inner, city)?;
        Self::usable(&self.ctx, entry).then_some(entry.wind_kmh)
    }

    /// What else the cached station measured.
    pub fn get_details(&self, city: &str) -> Option<ObservationDetails> {
        let inner = lock_unpoisoned(&self.ctx.inner);
        let entry = Self::entry_for(&inner, city)?;
        Self::usable(&self.ctx, entry).then(|| entry.details.clone())
    }

    /// Whether usable cached data reads as last-known: due for a network
    /// refresh, or an observation held through an outage.
    ///
    /// Refresh cadence follows when the response was fetched. An ordinary
    /// observation's age (up to [`OBSERVATION_MAX_AGE_S`]) does not make a
    /// freshly fetched, still-usable response last-known; one past it,
    /// served under [`OUTAGE_HOLD_MAX_AGE_S`], always does.
    pub fn stale(&self, city: &str) -> bool {
        let inner = lock_unpoisoned(&self.ctx.inner);
        Self::entry_for(&inner, city).is_some_and(|entry| {
            Self::usable(&self.ctx, entry)
                && ((self.ctx.clock)() - entry.fetched_at >= CACHE_TTL_S
                    || (self.ctx.wall_clock)() - entry.observed_at > OBSERVATION_MAX_AGE_S)
        })
    }

    /// Whether any live observation has been seen this session.
    ///
    /// The weather layer uses this to tell "the network is having a moment"
    /// (hold last-known conditions) apart from "this session has never been
    /// online" (the only case where simulated fallback is honest).
    pub fn has_any_observation(&self) -> bool {
        !lock_unpoisoned(&self.ctx.inner).obs_by_station.is_empty()
    }

    /// Whether a network request for this location is actually in flight.
    pub fn refreshing(&self, city: &str) -> bool {
        lock_unpoisoned(&self.ctx.inner).check(city).running()
    }

    /// Where this key's live weather checks stand.
    pub fn check_state(&self, city: &str) -> LiveCheck {
        lock_unpoisoned(&self.ctx.inner).check(city)
    }

    /// Age of the cached station observation, separate from fetch activity.
    pub fn observation_age_s(&self, city: &str) -> Option<f64> {
        let inner = lock_unpoisoned(&self.ctx.inner);
        let entry = Self::entry_for(&inner, city)?;
        Some(((self.ctx.wall_clock)() - entry.observed_at).max(0.0))
    }

    /// Whether the most recent completed refresh attempt failed.
    pub fn refresh_failed(&self, city: &str) -> bool {
        lock_unpoisoned(&self.ctx.inner)
            .check(city)
            .refresh_failed()
    }

    /// True when live data is not usable *and* a fetch has failed.
    ///
    /// Lets callers tell a still-loading first fetch (hold steady, no warm-up
    /// flicker) apart from a genuine offline state (fall back to simulated
    /// weather). False while data is cached or the first request is in
    /// flight. A retry after a failure stays unavailable while it runs: the
    /// player is still on simulated weather, and reading the retry as
    /// "loading" flipped the source every minute, re-announcing the fallback
    /// after each failed retry (agent drive, 2026-09-24).
    pub fn unavailable(&self, city: &str) -> bool {
        let inner = lock_unpoisoned(&self.ctx.inner);
        if Self::entry_for(&inner, city).is_some_and(|entry| Self::usable(&self.ctx, entry)) {
            return false;
        }
        inner.check(city).last().failed_at().is_some()
    }

    /// Ensure fresh data for `city` is available or being fetched, from the
    /// National Weather Service.
    pub fn request(&self, city: &str, lat: f64, lon: f64) {
        self.request_from(WeatherService::UnitedStates, city, lat, lon);
    }

    /// Ensure fresh data for `city` is available or being fetched, from the
    /// service the game's data picked for the place.
    pub fn request_from(&self, service: WeatherService, city: &str, lat: f64, lon: f64) {
        let now = (self.ctx.clock)();
        let station = Self::service_identity(service, lat, lon);
        {
            let mut inner = lock_unpoisoned(&self.ctx.inner);
            if inner.check(city).running() {
                return;
            }
            if let Some(entry) = inner.obs_by_station.get(&station) {
                if Self::usable(&self.ctx, entry) && now - entry.fetched_at < CACHE_TTL_S {
                    // Another key already fetched this place: alias and serve it.
                    inner
                        .station_for_key
                        .insert(city.to_string(), station.clone());
                    if inner.check(city).last().failed_at().is_some() {
                        inner.advance(city, CheckEvent::ServedByAnother);
                    }
                    return;
                }
            }
            if !inner.check(city).may_start(now) {
                return;
            }
            inner.advance(city, CheckEvent::Start);
        }
        let ctx = self.ctx.clone();
        let city = city.to_string();
        if self.threaded {
            let handle = std::thread::Builder::new()
                .name(format!("weather-{city}"))
                .spawn(move || {
                    run_worker(&ctx, service, &city, lat, lon);
                })
                .expect("spawn weather worker");
            lock_unpoisoned(&self.workers).push(handle);
        } else {
            run_worker(&ctx, service, &city, lat, lon);
        }
    }

    /// The worker body, runnable synchronously (the Python `_worker`).
    pub fn worker(&self, city: &str, lat: f64, lon: f64) -> WorkerOutcome {
        run_worker(&self.ctx, WeatherService::UnitedStates, city, lat, lon)
    }

    /// [`Self::worker`] for a service.
    pub fn worker_from(
        &self,
        service: WeatherService,
        city: &str,
        lat: f64,
        lon: f64,
    ) -> WorkerOutcome {
        run_worker(&self.ctx, service, city, lat, lon)
    }
}

/// The duck-typed surface `WeatherSystem` probes, over the shared state.
impl WeatherProvider for RealWeatherProvider {
    fn request(&mut self, city: &str, lat: f64, lon: f64) {
        RealWeatherProvider::request(self, city, lat, lon)
    }

    fn request_from(&mut self, service: WeatherService, city: &str, lat: f64, lon: f64) {
        RealWeatherProvider::request_from(self, service, city, lat, lon)
    }

    fn get(&mut self, city: &str) -> Option<WeatherKind> {
        RealWeatherProvider::get(self, city)
    }

    fn get_temperature(&mut self, city: &str) -> Option<f64> {
        RealWeatherProvider::get_temperature(self, city)
    }

    fn get_wind_kmh(&mut self, city: &str) -> Option<f64> {
        RealWeatherProvider::get_wind_kmh(self, city)
    }

    fn get_details(&mut self, city: &str) -> Option<ObservationDetails> {
        RealWeatherProvider::get_details(self, city)
    }

    fn unavailable(&mut self, city: &str) -> bool {
        RealWeatherProvider::unavailable(self, city)
    }

    fn stale(&mut self, city: &str) -> bool {
        RealWeatherProvider::stale(self, city)
    }

    fn refreshing(&mut self, city: &str) -> bool {
        RealWeatherProvider::refreshing(self, city)
    }

    fn refresh_failed(&mut self, city: &str) -> bool {
        RealWeatherProvider::refresh_failed(self, city)
    }

    fn observation_age_s(&mut self, city: &str) -> Option<f64> {
        RealWeatherProvider::observation_age_s(self, city)
    }

    fn check_key(&mut self, city: &str) -> Option<&'static str> {
        Some(self.check_state(city).key())
    }
}

pub mod check_state;
mod parse;
mod worker;
use worker::run_worker;
pub mod retry;
pub(crate) use parse::iso_timestamp;
pub use parse::{parse_observation, temp_to_c, visibility_to_mi, wind_to_kmh};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_diagnostics;
#[cfg(test)]
mod tests_reliability;
