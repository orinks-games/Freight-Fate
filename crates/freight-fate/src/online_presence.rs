//! Port of `freight_fate/online_presence.py` — optional online presence: an
//! opt-in "on duty" heartbeat to orinks.net.
//!
//! This module is the *only* place that knows about the Orinks presence API.
//! Gameplay code reports the same broad [`PresenceState`] lines it already
//! builds for Discord Rich Presence, tagged with what kind of screen sent them
//! ([`OnlineReport`]). The duty machine in [`ff_core::online_duty`] decides
//! whether the player is on the live drivers board: from the start of a drive
//! until they quit to the main menu, close the game, or nothing happens for
//! half an hour, with pauses, pickup docks and the terminal between loads
//! all counting as on duty. This service posts what the machine says the
//! board should show. The board then shows lines like "Road Star -- Driving:
//! Chicago to Dallas -- steel coils, 45% there".
//!
//! Everything here is best-effort and non-fatal by design, mirroring
//! `discord_presence`: if the player is offline, the site is down, or the
//! feature is disabled, the game plays exactly as before. All network I/O
//! runs on a background thread and no error ever propagates into the game
//! loop.
//!
//! Privacy: the feature is off by default and only ever sends the broad
//! activity strings above, authenticated by account-issued credentials the
//! player receives once through device-code activation (see
//! `online_activation`). The driver's display name lives on the site, tied
//! to their Orinks account; the game never transmits profile names, save
//! data, or anything about the real player. Every request's User-Agent does
//! carry the game's build identity (see [`client_version`]) so the site can
//! tell which release a post came from -- moderation and bug triage data,
//! never shown publicly.

use std::sync::Arc;

use serde_json::{json, Value};

#[cfg(doc)]
use crate::discord_presence::PresenceState;
use crate::net::{self, Headers, NetError, SharedTransport, Tier, Transport};
use crate::updater::{self, BuildInfo};

/// The package version this build reports from source (`freight_fate.__version__`).
pub const PACKAGE_VERSION: &str = env!("CARGO_PKG_VERSION");

// The www host, deliberately: the apex orinks.net answers API calls with a
// 307 redirect to www, and urllib will not re-send a POST body through a
// redirect -- so heartbeats against the apex fail with HTTPError 307.
pub const PRODUCTION_BASE_URL: &str = "https://www.orinks.net";

// Production, as of the 1.9 cutover (2026-09-20). The 1.9 test line spent
// the prerelease pointed at the staged orinks-net deployment
// (dev.orinks.net, its own backend) so testers could exercise the 1.9
// validator and profile fields without touching production accounts or the
// live board. That backend went to production with the server stack, so the
// game reads the real site again.
//
// The staging site stayed up after the cutover for builds that still carried
// the old value, and closed on 2026-10-02; those builds can no longer reach
// it. Their staging careers never followed them here: driver identities,
// cloud backups and public profiles lived on the staging deployment and do
// not exist on production, so a staging player on a post-cutover build
// started fresh.
pub const DEFAULT_BASE_URL: &str = PRODUCTION_BASE_URL;

// Presence is by far the biggest source of backend reads and writes -- a
// driver on a long haul beats for hours, and it is the single largest line in
// the site's database usage -- so beat every two and a half minutes. The board
// drops a driver six minutes after their last beat, which still absorbs one
// dropped request before anyone is called gone; keep this and PRESENCE_TTL_MS
// on the server in step, and widen the server's window first, or a single lost
// beat will blink a driver off the board.
//
// Only the keep-alive slows down. A change of activity still pushes within
// MIN_CHANGE_INTERVAL_S, so going on duty, pulling over, or starting a new leg
// still reaches the board in seconds.
pub const HEARTBEAT_INTERVAL_S: f64 = 150.0;

// When the activity changes (new leg, pulled over, back on the road), push
// the update sooner than the next heartbeat -- but never more often than this.
pub const MIN_CHANGE_INTERVAL_S: f64 = 15.0;

// The duty machine's windows, defined beside it in ff-core: the grace after
// the screens stop reporting, the half hour without a sign of life (the truck
// covering ground, or the drive's line changing) or paused or at the terminal
// that takes a driver off, and the minute a pause must last before the board
// shows it. The server hides idle rows on the same half-hour clock
// (PRESENCE_IDLE_MS in orinks-net's freightFate.ts), and a beat that carries
// `alive` keeps a rolling driver's row inside it.
pub use ff_core::online_duty::{IDLE_SIGNOFF_S, OFF_DUTY_GRACE_S, PAUSE_HOLD_S};

// The paused board line's activity. A pause is not the end of a shift, so a
// paused player stays on the drivers list (and nobody's duty watch calls them
// off duty for a bathroom break). A pause shorter than PAUSE_HOLD_S tells the
// board nothing; a longer one posts this once, with the drive's own detail,
// and then sends no heartbeats at all. The server holds a row that said this
// for the idle window instead of the heartbeat one (PAUSED_ACTIVITY in
// orinks-net's freightFate.ts; keep the two strings equal), so after
// IDLE_SIGNOFF_S the pause ages off with one sign-off. Resuming re-lists the
// driver in seconds.
pub const PAUSED_ACTIVITY: &str = "Paused";

// The drivers-board detail ends with what the cab radio is playing, opened by
// this phrase. A live stream's song title changes every few minutes on its
// own, so the idle clock reads the snapshot without it: a truck parked with
// the radio on is as idle as one parked in silence, and used to beat (and
// rewrite the board) all night, one song at a time (2026-10-03). The server
// strips the same clause before dating a change (RADIO_CLAUSE in orinks-net's
// freightFate.ts; keep the two strings equal).
pub const RADIO_CLAUSE: &str = "listening to ";

/// Overrides the Orinks site root, for development, tests and the staging
/// agent session.
pub const ONLINE_URL_ENV: &str = "FREIGHT_FATE_ONLINE_URL";

/// The Orinks site root, overridable for development and tests.
pub fn base_url() -> String {
    std::env::var(ONLINE_URL_ENV)
        .unwrap_or_else(|_| DEFAULT_BASE_URL.to_string())
        .trim_end_matches('/')
        .to_string()
}

// The site's backend, answering the game's presence calls itself. The
// heartbeat, the drivers board and the driver directory go here rather than
// through orinks.net: every call through the site was a request against its
// hosting plan's monthly allowance, and a game left open makes them all day.
// The paths are the same as the site's without the leading /api, and the
// answers are identical -- the site's routes and these share their code
// (convex/http.ts and convex/freightFatePublicReads.ts in orinks-net).
// orinks.net keeps answering on its own paths for older builds.
pub const PRODUCTION_PRESENCE_API_URL: &str = "https://capable-rabbit-984.convex.site";

/// Overrides the presence backend root, for development and staging.
pub const ONLINE_API_URL_ENV: &str = "FREIGHT_FATE_ONLINE_API_URL";

/// Where one of the presence endpoints (`presence`, `directory`) lives.
///
/// [`ONLINE_API_URL_ENV`] names a backend directly. Without it, a build
/// pointed at another site with [`ONLINE_URL_ENV`] (a developer's machine,
/// the staging sandbox, the tests) keeps talking to that site's own routes,
/// since its backend is not this one; everything else talks to production's
/// backend.
pub fn presence_api_url(endpoint: &str) -> String {
    if let Ok(api) = std::env::var(ONLINE_API_URL_ENV) {
        return format!("{}/freight-fate/{endpoint}", api.trim_end_matches('/'));
    }
    if std::env::var_os(ONLINE_URL_ENV).is_some() {
        return format!("{}/api/freight-fate/{endpoint}", base_url());
    }
    format!("{PRODUCTION_PRESENCE_API_URL}/freight-fate/{endpoint}")
}

/// The player's driver setup page on whichever Orinks site this build
/// talks to, in the game's `language` (a catalog code: `pl`, `pt_BR`).
///
/// Defined once, because the path is not something a player can be expected
/// to remember or type: everything that sends them there has to name the
/// same address, and on a staged build it has to be the staged host. A
/// language the site has pages in gets its prefix
/// (`/pl/freight-fate/online/setup`); English and any other get the plain
/// address.
pub fn setup_page_url(language: &str) -> String {
    match ff_core::l10n::site_prefix(language) {
        Some(prefix) => format!("{}/{prefix}/freight-fate/online/setup", base_url()),
        None => format!("{}/freight-fate/online/setup", base_url()),
    }
}

/// The `language` field a request that answers with a page sends
/// orinks.net: the catalog code when the site has pages in it, `None` in
/// English (or a language the site lacks), so the request says nothing and
/// the page is English, as it always was.
pub fn site_language(language: &str) -> Option<&str> {
    ff_core::l10n::site_prefix(language).map(|_| language)
}

/// The build identity this game reports with every Orinks request.
///
/// Packaged builds report their release tag (`v1.8.0`, or
/// `nightly-20260711` on the dev channel); a source checkout, which has no
/// build stamp, reports `source-<version>`. The site records the latest
/// value per driver so moderation can tell which build a suspicious profile
/// or save came from. It says nothing about the player or the machine.
pub fn client_version() -> String {
    client_version_for(
        updater::load_build_info(PACKAGE_VERSION).as_ref(),
        PACKAGE_VERSION,
    )
}

/// [`client_version`] for a given build stamp (`None` from source).
pub fn client_version_for(build: Option<&BuildInfo>, version: &str) -> String {
    let tag = match build {
        Some(b) => b.tag.clone(),
        None => format!("source-{version}"),
    };
    // User-Agent product tokens must stay printable and space-free; version
    // strings already are, but a malformed build stamp must not be able to
    // break every request header.
    let clean: String = tag
        .chars()
        .filter(|c| ('!'..='~').contains(c))
        .take(64)
        .collect();
    if clean.is_empty() {
        "unknown".to_string()
    } else {
        clean
    }
}

/// The headers `_http_json` sends: the build's User-Agent, JSON content
/// type, the caller's extras, and -- only when the environment asks -- the
/// Vercel protection bypass.
pub fn request_headers(extra: &[(String, String)], bypass: Option<&str>) -> Headers {
    let mut all: Headers = vec![
        (
            "User-Agent".to_string(),
            format!("FreightFate/{}", client_version()),
        ),
        ("Content-Type".to_string(), "application/json".to_string()),
    ];
    for (k, v) in extra {
        if let Some(slot) = all
            .iter_mut()
            .find(|(name, _)| name.eq_ignore_ascii_case(k))
        {
            slot.1 = v.clone();
        } else {
            all.push((k.clone(), v.clone()));
        }
    }
    if let Some(bypass) = bypass.filter(|b| !b.is_empty()) {
        // Vercel preview deployments are behind Deployment Protection, which
        // answers an unauthenticated API call with a redirect to SSO. This
        // lets a test build reach one without the project having to turn that
        // protection off for everybody. Unset in every shipped build.
        all.push(("x-vercel-protection-bypass".to_string(), bypass.to_string()));
    }
    all
}

/// `_http_json`: POST (or GET when `payload` is `None`) JSON to an Orinks
/// endpoint with the game's headers and decode the JSON reply.
pub fn http_json(
    url: &str,
    payload: Option<&Value>,
    headers: &[(String, String)],
    method: Option<&str>,
) -> Result<Value, NetError> {
    let bypass = std::env::var("FREIGHT_FATE_ONLINE_BYPASS").ok();
    let all = request_headers(headers, bypass.as_deref());
    net::request_json(Tier::Orinks, method, url, payload, &all)
}

/// The default [`Transport`]: [`http_json`] over the real network.
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultTransport;

impl Transport for DefaultTransport {
    fn call(
        &self,
        url: &str,
        payload: Option<&Value>,
        headers: &[(String, String)],
        method: Option<&str>,
    ) -> Result<Value, NetError> {
        http_json(url, payload, headers, method)
    }
}

/// The transport every service uses when none is injected.
pub fn default_transport() -> SharedTransport {
    Arc::new(DefaultTransport)
}

mod identity;

pub use identity::{
    allow_real_secret_store, clear_refused_secret_keys, real_secret_store_allowed,
    refused_secret_keys, secret_store_report, take_secret_store_timeout_notice, IdentityStore,
    KeyringStore, MemoryStore, OnlineIdentity, RefusingStore, SecretStore, TOKEN_SERVICE,
};

// -- verification and board helpers --------------------------------------------------

/// Check pasted credentials against Orinks without going on duty.
///
/// Posts one empty-activity presence request -- the server treats that as an
/// off-duty sign-off, so a valid pair changes nothing visible. Returns one
/// of `"ok"`, `"driver_not_found"` (the Driver ID is wrong),
/// `"unauthorized"` (the token is wrong or was rotated), `"rejected"`
/// (the server answered but refused the credentials for another reason,
/// e.g. a malformed paste), or `"error"` (network trouble; nothing
/// learned).
pub fn verify_identity(identity: &OnlineIdentity, transport: &dyn Transport) -> &'static str {
    let reply = transport.call(
        &presence_api_url("presence"),
        Some(&json!({"driverId": identity.driver_id, "activity": "", "detail": ""})),
        &identity.auth_headers(),
        None,
    );
    match reply {
        Ok(reply) => {
            if truthy(reply.get("ok")) {
                "ok"
            } else {
                "error"
            }
        }
        Err(e @ NetError::Http { .. }) => {
            let code = e.http_code().unwrap_or(0);
            if code == 404 {
                return "driver_not_found";
            }
            if code == 401 {
                return "unauthorized";
            }
            // Keep the server's own explanation (Convex sends a JSON error body)
            // so a player-attached log tells us *why* a paste was refused.
            let body = e.body_excerpt();
            log::warn!("Online identity check failed: HTTP {code} {body}");
            if (400..500).contains(&code) {
                "rejected"
            } else {
                "error"
            }
        }
        Err(e) => {
            log::warn!("Online identity check failed: {e}");
            "error"
        }
    }
}

/// Set the authoritative public Profile-sharing state on orinks.net.
pub fn set_profile_sharing(
    identity: &OnlineIdentity,
    enabled: bool,
    transport: &dyn Transport,
) -> &'static str {
    let reply = transport.call(
        &format!("{}/api/freight-fate/profile-sharing", base_url()),
        Some(&json!({"driverId": identity.driver_id, "enabled": enabled})),
        &identity.auth_headers(),
        None,
    );
    match reply {
        Ok(reply) => {
            if truthy(reply.get("ok")) && reply.get("enabled") == Some(&Value::Bool(enabled)) {
                "ok"
            } else {
                "error"
            }
        }
        Err(NetError::Http { code, .. }) => {
            if code == 404 {
                return "driver_not_found";
            }
            if code == 401 {
                return "unauthorized";
            }
            log::warn!("Profile sharing update failed: HTTP {code}");
            "error"
        }
        Err(e) => {
            log::warn!("Profile sharing update failed: {e}");
            "error"
        }
    }
}

/// The current public drivers board, or `None` when unreachable.
///
/// Each entry has `displayName`, `activity`, `detail` and `updatedAt`
/// (epoch milliseconds). Called from a background thread by the in-game
/// "Drivers on duty" view; never called on the game loop.
pub fn fetch_board(transport: &dyn Transport) -> Option<Vec<Value>> {
    let reply = transport
        .call(&presence_api_url("presence"), None, &[], None)
        .map_err(|e| log::debug!("Online presence board fetch failed: {e}"))
        .ok()?;
    match reply.get("drivers") {
        Some(Value::Array(items)) => Some(items.clone()),
        _ => None,
    }
}

/// Every driver with a public profile, on duty or not, in the order the site
/// reads them: on duty first, then by when they were last on duty. `None`
/// when the site could not be reached.
pub fn fetch_directory(transport: &dyn Transport) -> Option<Vec<Value>> {
    let reply = transport
        .call(&presence_api_url("directory"), None, &[], None)
        .map_err(|e| log::debug!("Driver directory fetch failed: {e}"))
        .ok()?;
    match reply.get("drivers") {
        Some(Value::Array(items)) => Some(items.clone()),
        _ => None,
    }
}

/// The site's answer when asked for one driver's public profile.
#[derive(Debug, Clone, PartialEq)]
pub enum ProfileFetch {
    /// The profile as the site sent it: `driver`, `snapshot`, `presence`,
    /// `achievementCount`, `recentAchievements`, `events`.
    Profile(Value),
    /// The site answered, and this driver has no public profile: unknown,
    /// private, or held back. The site does not say which, and neither
    /// does the game.
    NotPublic,
    /// No usable answer.
    Unreachable,
}

/// One driver's public profile, as the in-game profile screen reads it.
///
/// Public data over the same unauthenticated door as the drivers list, so
/// it works with or without the player's own account. Called from a
/// background thread; never on the game loop.
pub fn fetch_driver_profile(driver_id: &str, transport: &dyn Transport) -> ProfileFetch {
    // Driver ids are slugs (letters, digits, dash, underscore). Anything else
    // has no business in a path, so it is dropped rather than encoded.
    let slug: String = driver_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if slug.is_empty() {
        return ProfileFetch::NotPublic;
    }
    let url = format!("{}/api/freight-fate/drivers/{slug}", base_url());
    match transport.call(&url, None, &[], None) {
        Ok(reply) if reply.get("driver").is_some_and(Value::is_object) => {
            ProfileFetch::Profile(reply)
        }
        Ok(other) => {
            log::debug!("Driver profile fetch for {slug} answered without a driver: {other}");
            ProfileFetch::Unreachable
        }
        Err(e) if e.http_code() == Some(404) => ProfileFetch::NotPublic,
        Err(e) => {
            log::debug!("Driver profile fetch for {slug} failed: {e}");
            ProfileFetch::Unreachable
        }
    }
}

/// Python truthiness of a JSON value (`bool(reply.get("ok"))`).
pub(crate) fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

/// `str(value)` for the scalar JSON values a reply can carry.
pub(crate) fn py_str(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Bool(true) => "True".to_string(),
        Value::Bool(false) => "False".to_string(),
        Value::Null => "None".to_string(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(f) = n.as_f64() {
                ff_core::pyfmt::py_str_float(f)
            } else {
                n.to_string()
            }
        }
        other => other.to_string(),
    }
}

mod service;

pub(crate) use service::join_with_timeout;
pub use service::{without_radio, DutyStatus, OnlinePresence, OnlinePresenceOptions, OnlineReport};
