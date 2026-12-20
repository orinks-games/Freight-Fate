//! Terminal hub: dispatch board, garage, upgrades, trucks, and route
//! selection (port of `freight_fate/states/city.py`).
//!
//! The Python module was one 2000-line file; here it is split by screen:
//! [`CityMenuState`] lives in `city/terminal.rs`, the dispatch board and its
//! detail reader in `city/board.rs`, the terminal's Time and weather readout
//! in `city/weather.rs`, and the two small side menus (bobtail destination,
//! paying down a balance) in `city/extras.rs`. The free functions the tests
//! and the other screens reach for -- the cache key, opening the freight
//! market, the assigned reposition roll -- stay here, as do the re-exports
//! the Python module made (`from .city_pickup import ...`,
//! `from .city_business import ...`) so `states::city::X` resolves the way
//! `freight_fate.states.city.X` did.
//!
//! # Handing over the wheel
//!
//! Dispatch, the bobtail menu and the loaded departure all reach the road
//! through one [`launch_driving`], which builds the real `DrivingState`,
//! restores what the departure carries onto it, snapshots the trip, speaks
//! the departure line and pushes the drive. [`todo_state`] is what that
//! function used to push, and is kept only for a screen no port has claimed
//! yet; nothing in this module reaches for it now.

use serde_json::{Map, Value};

use ff_core::data::world::World;
use ff_core::data::world_models::Route;
use ff_core::input_hints::TOUCH;
use ff_core::models::business::{is_owner_operator, COMPANY_DRIVER, INDEPENDENT_AUTHORITY};
use ff_core::models::enforcement;
use ff_core::models::home_base::{ParkedAt, ParkedKind};
use ff_core::models::jobs::relay::{fallback_reposition, relay_load, usable, RelayRequest};
use ff_core::models::jobs::{
    board_offer_count, came_from_city, departure_deadline_hours, job_from_payload, job_payload,
    normalize_job_cities, plan_hos, Job, JobBoard, OfferOptions, ACTIVE_TRIP_FAIRNESS_SLACK,
};
use ff_core::models::profile::Profile;
use ff_core::models::start_options::option_for_profile;
use ff_core::music::crc32;
use ff_core::playtest_levers::{forced_dispatch_destination, resolve_city_forgiving};
use ff_core::pyfmt::{fmt_f, fmt_grouped, py_int, round_py_n};
use ff_core::sim::hos::limits;
use ff_core::sim::season::player_calendar_hours;

use crate::app::{GameContext, Say};
use crate::states::base::{Menu, MenuItem, SimpleMenuState};
use crate::states::driving::DrivingState;
use crate::states::main_menu::TouchPracticeOfferState;
use crate::states::main_menu_help_phone::{
    render_phone_touch, FUEL_TOUCH_LINE, RADIO_POWER_TOUCH_LINE, SPEED_LIMIT_TOUCH_LINE,
};

mod board;
mod choose_carrier;
mod close_out;
mod extras;
pub(crate) mod ferry;
pub(crate) mod held_load;
mod terminal;
mod travel;
mod truck_status;
mod weather;

pub use board::{
    describe_job, locked_reason, trailer_note, JobBoardState, JobDetailState, TourOfferState,
    JOB_BOARD_INTRO_HELP,
};
pub use choose_carrier::ChooseCarrierState;
pub use close_out::CloseOutCareerState;
pub use extras::{ApplyToCarrierState, BobtailDestState, PayDebtState};
pub use ferry::FerrySailingsState;
pub(crate) use ferry::{ferry_row_help, has_sailings, in_alaska};
pub(crate) use terminal::local_zone as city_local_zone;
pub use terminal::CityMenuState;
pub(crate) use travel::{launch_empty_drive, relocate_home_base_here};
pub use travel::{
    BobtailCityPickerState, BobtailModeState, BobtailRegionPickerState, DestinationCityPickerState,
    DestinationGoalMenuState, DestinationRegionPickerState, TimeOffState,
};
pub use truck_status::TruckStatusState;

// `from .city_pickup import ...` / `from .city_business import ...`: the
// Python module re-exported these, and the tests import them from here.
pub use crate::states::city_business::{
    BusinessStatusState, BuyInState, EndorsementCourseState, TrailerProgramState, TruckShopState,
    UpgradeShopState,
};
pub use crate::states::city_garage::GarageState;
pub use crate::states::city_pickup::{
    job_origin_exists, pickup_snapshot, route_planning_summary, PickupFacilityState,
    RouteSelectState, PICKUP_CHECK_IN_MIN, PICKUP_LOADING_MIN,
};

// -- the loaded career --------------------------------------------------------------

/// `ctx.profile` where the Python read it unguarded: every screen under the
/// terminal runs with a career loaded, and reaching one without is the same
/// programming error an `AttributeError` on `None` was.
pub(crate) fn profile(ctx: &GameContext) -> &Profile {
    ctx.profile
        .as_ref()
        .expect("the terminal screens run with a loaded career")
}

pub(crate) fn dispatch_calendar_hours(ctx: &mut GameContext) -> f64 {
    let p = profile(ctx);
    player_calendar_hours(
        p.game_hours,
        Some(p.calendar_game_hours()),
        ctx.real_weather_provider().is_some() && ctx.settings.live_weather_controls_calendar,
    )
}

pub(crate) fn profile_mut(ctx: &mut GameContext) -> &mut Profile {
    ctx.profile
        .as_mut()
        .expect("the terminal screens run with a loaded career")
}

/// Where the truck is parked right now: an impound lot after a police tow,
/// else the carrier terminal in the home terminal city, else the facility it last delivered or dropped at, else
/// the city's travel center or truck parking, else just the city. Never a
/// yard in another city and never a bare "Terminal" (see
/// `ff_core::models::home_base`).
pub(crate) fn parked_at(ctx: &GameContext) -> ParkedAt {
    profile(ctx).parked_at(ctx.world)
}

/// Python `str.capitalize()`: first character upper, the rest lower.
pub(crate) fn py_capitalize(text: &str) -> String {
    ff_core::data::world_models::py_capitalize(text)
}

/// First character upper, the rest as written: a sentence opening on a
/// street or city name keeps "US 83" and "Abilene" as they are spelled.
pub(crate) fn upper_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

pub(crate) fn record_city_duty(
    ctx: &mut GameContext,
    status: &str,
    start_hour: f64,
    end_hour: f64,
    note: &str,
) {
    if ctx.profile.is_none() {
        return;
    }
    let p = profile(ctx);
    let place =
        if p.carrier_home_time() == ff_core::models::carrier_home_time::CarrierHomeTime::Working {
            parked_at(ctx).name
        } else {
            ctx.world.spoken_city(p.driver_city(), Some(true))
        };
    profile_mut(ctx)
        .duty_log
        .record(status, start_hour, end_hour, &place, note);
    if status == "on_duty_not_driving" {
        city_on_duty_fatigue(ctx, start_hour, end_hour);
    } else {
        // A sleep, a course or a suspension served: a lift that wore off
        // in it is paid back silently, as a sleep on the road does.
        profile_mut(ctx).repay_stimulant_loan(end_hour);
    }
}

/// The fatigue on-duty time in town builds, from `start_hour` to
/// `end_hour` on the career clock: a third of the driving rate for the hour
/// of day where the driver stands, the same as on duty at a road stop. A
/// coffee or drink that wore off in that time is left for the road, where
/// its line is spoken once the driver is back at the wheel.
pub(crate) fn city_on_duty_fatigue(ctx: &mut GameContext, start_hour: f64, end_hour: f64) {
    if ctx.profile.is_none() {
        return;
    }
    let start_local = ff_core::sim::timezones::to_local(start_hour, terminal::local_zone(ctx));
    let mode_rate =
        ff_core::sim::driving_modes::tuning_for_time_scale(ctx.settings.time_scale).fatigue_rate;
    let p = profile_mut(ctx);
    let minutes = (end_hour - start_hour) * 60.0;
    let gain = ff_core::sim::hos::on_duty_fatigue_gain(start_local, minutes, |h| {
        mode_rate * p.fatigue_buff_rate(start_hour + h)
    });
    p.fatigue = (p.fatigue + gain).min(100.0);
}

/// 10-hour sleeps required to cover `drive_h`, given the driving hours left
/// in the current shift and full-shift capacity after each sleep.
pub(crate) fn sleeps_needed(drive_h: f64, first_shift_h: f64, shift_h: f64) -> i64 {
    if drive_h <= first_shift_h + 1e-9 {
        return 0;
    }
    (((drive_h - first_shift_h) / shift_h - 1e-9).ceil() as i64).max(1)
}

// Empty-drive range for shopping another city's board.
pub const BOBTAIL_RANGE_MI: f64 = 400.0;

// How long a manual "Save game" waits for its cloud backup result before
// handing the attempt back to the background retry. Long enough for a normal
// round trip, short enough that a dead network never holds the answer hostage.
pub const BACKUP_RESULT_WAIT_S: f64 = 10.0;

/// Has this driver taken their first load out?
///
/// Reads "first_day", the badge that is actually awarded. It used to read
/// "first_dispatch", which was folded INTO "first_day" at the pickup and has
/// not been awarded since -- so this answered false for everyone, forever,
/// and the board's recommended dispatch never appeared for any driver who was
/// not on a company training profile (found by audit, 2026-09-20).
pub fn first_dispatch_done(profile: &Profile) -> bool {
    profile.achievements.iter().any(|a| a == "first_day")
}

// Gated off the 1.9 release line (owner + Josh, 2026-07-27): the school is
// not finished and 1.9 is feature-frozen. The code stays -- reverting
// woven-in work mid-freeze invites regressions -- and the 2.0 line flips
// this flag to finish it properly.
pub const DRIVING_SCHOOL_ENABLED: bool = false;

pub fn first_day_guidance_active(profile: &Profile) -> bool {
    let deliveries = profile.career.deliveries;
    !first_dispatch_done(profile) && deliveries <= 0
}

/// The briefing as one spoken line, as career creation says it.
pub fn first_day_orientation_message(ctx: &GameContext, prefix: &str) -> String {
    first_day_orientation_lines(ctx, prefix).join(" ")
}

/// The briefing one sentence per line, for the terminal's re-readable
/// screen.
pub fn first_day_orientation_lines(ctx: &GameContext, prefix: &str) -> Vec<String> {
    let p = profile(ctx);
    if p.is_unassigned_company_driver() {
        return vec![format!(
            "{prefix}You have no carrier right now. {}",
            ff_core::models::career_objectives::NO_CARRIER_OBJECTIVE
        )];
    }
    let option = option_for_profile(p);
    // At the carrier terminal (where every new career starts), say what
    // happens there. Its name already says the city ("Northstar Freight
    // Lines Chicago terminal"), so the city is not said again. Anywhere
    // else, just where the truck is.
    let parked = parked_at(ctx);
    let where_line = if parked.kind == ParkedKind::CarrierTerminal {
        if option.is_owner_operator() {
            format!("Lease orientation and your truck are at {}.", parked.name)
        } else {
            format!("Orientation and your truck are at {}.", parked.name)
        }
    } else {
        format!("Truck parked {}.", first_day_parked_location(ctx))
    };
    let mut lines = if option.is_owner_operator() {
        vec![
            format!(
                "{prefix}First-day briefing: leased to {}.",
                option.carrier_name
            ),
            where_line,
            format!(
                "New truck with a full tank, and {} dollars of working capital.",
                fmt_grouped(p.money(), 0)
            ),
            "Fuel, repairs, wear, trailers, and reserves come out of your cash.".to_string(),
        ]
    } else {
        let mut lines = vec![
            format!("{prefix}First-day briefing: {}.", option.carrier_name),
            where_line,
        ];
        // Say how a hire got to an out-of-town carrier terminal.
        if let Some(home) = travelled_from_home_city(ctx, p) {
            lines.push(format!(
                "The carrier paid your travel from {home} and a hotel."
            ));
        }
        lines.extend([
            "Carrier covers fuel, repairs, insurance, and trailers.".to_string(),
            format!("Dispatch style: {}.", option.dispatch_profile().summary()),
            "Dispatch assigns your loads. A refusal goes on your record.".to_string(),
        ]);
        lines
    };
    if crate::device::phone() && ctx.touch_hints() {
        lines.extend(
            [
                FUEL_TOUCH_LINE,
                SPEED_LIMIT_TOUCH_LINE,
                RADIO_POWER_TOUCH_LINE,
            ]
            .into_iter()
            .filter_map(|line| render_phone_touch(&ctx.bindings, line)),
        );
    }
    lines.push("Next: the dispatch board.".to_string());
    lines
}

/// The spoken home city a company hire travelled from, when the career's
/// picked home city is not its carrier terminal city.
fn travelled_from_home_city(ctx: &GameContext, p: &Profile) -> Option<String> {
    if p.home_city.trim().is_empty() {
        return None;
    }
    let home = ctx.world.resolve_city_key(&p.home_city);
    if home == ctx.world.resolve_city_key(&p.home_terminal_city) {
        return None;
    }
    Some(ctx.world.spoken_city(&home, None))
}

/// "at {place} in the {city} service area" (or "in the {city} service area" when
/// only the city is known) for the first-day briefing. Spoken city, never
/// the map key: the raw key read "parked at Chicago Company Yard in the
/// chicago_il_us service area" (found by the first agent-driven playtest,
/// 2026-08-30).
pub(crate) fn first_day_parked_location(ctx: &GameContext) -> String {
    parked_at(ctx).service_area_phrase(ctx.world)
}

/// The refusal for any drive started from the terminal while the CDL is
/// suspended or disqualified, or `None` when the driver may drive.
pub(crate) fn cdl_drive_refusal(ctx: &GameContext) -> Option<String> {
    let p = ctx.profile.as_ref()?;
    let record = &p.driving_record;
    (record.lifetime_disqualified || record.suspended(p.game_hours))
        .then(|| ff_core::models::enforcement::suspension_drive_refusal_line(p))
}

// -- the dispatch board cache -------------------------------------------------------

/// The cache key a stored board is valid under: a JSON object, because it
/// is stored beside the board in the save and compared whole on reopen.
pub fn dispatch_cache_key(p: &Profile) -> Value {
    let mut endorsements: Vec<String> = p
        .career
        .endorsements()
        .into_iter()
        .map(str::to_string)
        .collect();
    endorsements.sort();
    let mut trailer_programs = p.trailer_programs.clone();
    trailer_programs.sort();
    let mut key = Map::new();
    key.insert("city".into(), Value::from(p.current_city.clone()));
    key.insert("market_day".into(), Value::from(p.market_day()));
    key.insert("market_seed".into(), Value::from(p.market.seed));
    key.insert("market_state_day".into(), Value::from(p.market.day));
    key.insert(
        "business_status".into(),
        Value::from(p.business_status.clone()),
    );
    key.insert("carrier_key".into(), Value::from(p.carrier_key.clone()));
    if p.hiring_carrier().is_some() {
        key.insert("carrier_run_band".into(), Value::from(true));
    }
    key.insert(
        "authority_readiness".into(),
        Value::from(p.authority_readiness),
    );
    key.insert("trailer_programs".into(), Value::from(trailer_programs));
    key.insert("level".into(), Value::from(p.career.level()));
    key.insert("endorsements".into(), Value::from(endorsements));
    key.insert(
        "count".into(),
        Value::from(board_offer_count(p.career.level()) as i64),
    );
    // A board cached before dispatch lost faith in you must not outlive
    // the trust that built it.
    key.insert("trust".into(), Value::from(enforcement::standing_band(p)));
    key.insert(
        "force_dest".into(),
        Value::from(forced_dispatch_destination()),
    );
    // A driver on their own authority finds their own freight; a board
    // cached while their last carrier's routes still bound it (an empty one
    // outside that carrier's home state) is drawn again.
    if p.lane_authority().own_authority {
        key.insert("own_freight".into(), Value::from(true));
    }
    if let Some(goal) = p.hos.destination_goal.working_toward_city() {
        key.insert("destination_goal".into(), Value::from(goal.to_string()));
    }
    Value::Object(key)
}

/// Python `repr(sorted(key.items()))` for the cache key above: the string
/// the reposition roll is seeded from, so the same board rolls the same way
/// here as it did there.
fn py_repr_sorted_items(key: &Value) -> String {
    fn repr_str(s: &str) -> String {
        if s.contains('\'') && !s.contains('"') {
            format!("\"{s}\"")
        } else {
            format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
        }
    }
    fn repr_value(v: &Value) -> String {
        match v {
            Value::Bool(true) => "True".to_string(),
            Value::Bool(false) => "False".to_string(),
            Value::Null => "None".to_string(),
            Value::Number(n) => n.to_string(),
            Value::String(s) => repr_str(s),
            Value::Array(items) => {
                let parts: Vec<String> = items.iter().map(repr_value).collect();
                format!("[{}]", parts.join(", "))
            }
            Value::Object(map) => {
                let parts: Vec<String> = map
                    .iter()
                    .map(|(k, v)| format!("{}: {}", repr_str(k), repr_value(v)))
                    .collect();
                format!("{{{}}}", parts.join(", "))
            }
        }
    }
    let Some(map) = key.as_object() else {
        return repr_value(key);
    };
    let mut items: Vec<(&String, &Value)> = map.iter().collect();
    items.sort_by(|a, b| a.0.cmp(b.0));
    let parts: Vec<String> = items
        .iter()
        .map(|(k, v)| format!("({}, {})", repr_str(k), repr_value(v)))
        .collect();
    format!("[{}]", parts.join(", "))
}

/// Open the dispatch board: restore the cached board when it is still
/// current, else build a fresh one and cache it. Pushes the board and
/// returns its jobs.
/// The dispatch board's jobs as the driver would open them: the cached
/// board when it is still current, else a fresh one, cached. The second
/// value is the playtest lever's note, when a lever forced a load.
pub(crate) fn dispatch_board_jobs(ctx: &mut GameContext) -> (Vec<Job>, String) {
    let world = ctx.world;
    let (key, cache, hos) = {
        let p = profile_mut(ctx);
        let market_changed = p.market.advance_to(p.market_day());
        let key = dispatch_cache_key(p);
        let cache = if market_changed {
            None
        } else {
            p.dispatch_board_cache.clone()
        };
        (key, cache, p.hos.clone())
    };
    let seed = ctx.dispatch_board_seed;
    if let Some(seed) = seed {
        ctx.dispatch_board_seed = Some(seed.wrapping_add(1));
    }
    // Ferry loads are booked on the sailing the driver hears at the
    // terminal: the timetable read on the same calendar.
    let ferry_clock = crate::states::city::ferry::ferry_clock(ctx);
    let now_h = profile(ctx).game_hours;
    let cal_hours = dispatch_calendar_hours(ctx);
    let mut board = JobBoard::new(world, seed, Some(&hos))
        .with_calendar_hours(cal_hours)
        .with_ferry_clock(now_h, ferry_clock);
    {
        let p = profile(ctx);
        if p.career.deliveries > 0 {
            board = board.with_game_hours(now_h);
        }
        // Trailer programs lock loads only for a driver who pays for them,
        // the same test as the board's own locked rows (`locked_reason`).
        if is_owner_operator(&p.business_status) {
            let mut compatible = p.active_trailer_programs();
            compatible.extend(p.visible_owned_trailers());
            board = board.with_trailer_programs(compatible);
        }
        if let Some(home) = ff_core::models::home_base::home_time_target(
            ctx.world,
            &p.home_terminal_city,
            &p.home_city,
            p.hiring_carrier().is_some(),
        ) {
            board = board.with_home_city(&home);
        }
        if let Some(goal) = p.hos.destination_goal.working_toward_city() {
            board = board.with_destination_goal(goal);
        }
    }
    let mut lever_note = String::new();
    let mut jobs: Option<Vec<Job>> = None;
    if let Some(cache) = cache.as_ref().and_then(Value::as_object) {
        if !cache.is_empty() && cache.get("key") == Some(&key) {
            // Cached payloads may predate the slug migration; normalize their
            // city references so a restored board keeps resolving.
            let restored: Option<Vec<Job>> = cache
                .get("jobs")
                .and_then(Value::as_array)
                .map(|payloads| {
                    payloads
                        .iter()
                        .map(|payload| {
                            let mut job = job_from_payload(payload.as_object()?)?;
                            normalize_job_cities(&mut job, world);
                            Some(job)
                        })
                        .collect::<Option<Vec<Job>>>()
                })
                .unwrap_or(Some(Vec::new()));
            // A board cached into the save can outlive the world it was built
            // from: an update that retires a pickup facility leaves an offer
            // nobody can be sent to, and accepting it is where that fails. One
            // stale offer retires the whole cached board.
            if let Some(restored) = restored {
                if restored.iter().all(|job| job_origin_exists(job, world)) {
                    jobs = Some(restored);
                }
            }
        }
    }
    let jobs = match jobs {
        Some(jobs) => jobs,
        None => {
            let mut fresh = {
                let force_tour = ctx.playtest_force_tour_offer;
                let p = profile(ctx);
                let endorsements: Vec<&str> = p.career.endorsements().into_iter().collect();
                // Where the truck came from shapes where dispatch sends it
                // next: the straight return is damped, cities behind the
                // truck lean down, so a career traces loops, not bounces.
                let came_from = came_from_city(world, &p.recent_lanes, &p.current_city);
                let base_count = enforcement::board_offers_for_band(
                    board_offer_count(p.career.level()) as i64,
                    enforcement::standing_band(p),
                )
                .max(0) as usize;
                let doy =
                    ff_core::models::freight_geography::day_of_year_from_calendar_hours(cal_hours);
                let origin_key = world.resolve_city_key(&p.current_city);
                let origin_region = world
                    .cities
                    .get(&origin_key)
                    .map(|c| c.region.as_str())
                    .unwrap_or("");
                let count = ff_core::models::freight_geography::scale_board_offer_count(
                    base_count,
                    origin_region,
                    doy,
                    p.market.seed as u64,
                    p.market.day,
                );
                let destination_goal = p.hos.destination_goal.working_toward_city().unwrap_or("");
                board.offers(
                    &p.current_city,
                    &endorsements,
                    OfferOptions {
                        // How much freight dispatch will show you is a matter of
                        // trust: the band the dispatch trust line speaks, so a
                        // record or debt holding it down holds the board down
                        // too (owner, 2026-09-28).
                        count,
                        level: p.career.level(),
                        market: Some(&p.market),
                        carrier_key: Some(&p.carrier_key),
                        direct_freight: p.business_status == INDEPENDENT_AUTHORITY,
                        came_from: came_from.as_deref(),
                        lane_authority: Some(p.lane_authority()),
                        calendar_hours: cal_hours,
                        market_seed: p.market.seed as u64,
                        market_day: p.market.day,
                        home_city: &p.home_city,
                        home_terminal_city: &p.home_terminal_city,
                        hos_mode: &ctx.settings.hos_mode,
                        force_tour_offer: force_tour,
                        destination_goal,
                    },
                )
            };
            ctx.playtest_force_tour_offer = false;
            let relay = relay_load_for_board(ctx, &key, &fresh, (now_h, ferry_clock));
            if let Some(relay) = relay {
                if !fresh.is_empty() {
                    // Replaces a slot rather than adding one: the board still shows
                    // exactly as many entries as the player's level and trust earn.
                    // The farthest ordinary offer goes -- the one least likely to be
                    // what a driver actually wanted -- and the relay takes its row,
                    // so the posted order stands.
                    let slot = farthest_slot(&fresh, |_| true).unwrap_or(0);
                    fresh[slot] = relay;
                } else {
                    fresh.push(relay);
                }
            }
            lever_note = add_forced_board_job(ctx, &mut board, &mut fresh);
            let mut cache = Map::new();
            let forced = forced_dispatch_destination();
            let forced = (!forced.is_empty()).then(|| world.resolve_city_key(&forced));
            if let Some(tour_job) = held_load::tour_load(profile(ctx), world) {
                held_load::carry_tour_onto_board(&mut fresh, tour_job, &mut cache, |job| {
                    forced
                        .as_ref()
                        .is_some_and(|key| &world.resolve_city_key(&job.destination) == key)
                });
            }
            if let Some(held) = held_load::held_load(profile(ctx), world) {
                held_load::carry_onto_board(&mut fresh, held, &mut cache, |job| {
                    forced
                        .as_ref()
                        .is_some_and(|key| &world.resolve_city_key(&job.destination) == key)
                });
            }
            let payloads: Vec<Value> = fresh
                .iter()
                .map(|job| Value::Object(job_payload(job)))
                .collect();
            cache.insert("key".into(), key.clone());
            cache.insert("jobs".into(), Value::Array(payloads));
            profile_mut(ctx).dispatch_board_cache = Some(Value::Object(cache));
            ctx.save_profile();
            fresh
        }
    };
    let mut jobs = jobs;
    board::rebook_ferry_loads(ctx, &mut jobs);
    (jobs, lever_note)
}

pub fn open_freight_market(ctx: &mut GameContext) -> Vec<Job> {
    if profile(ctx).is_unassigned_company_driver() {
        // No carrier, no dispatcher: say so instead of an empty board.
        ctx.audio.play("ui/error");
        ctx.say(
            "You have no carrier, so there is no dispatch board. Choose Apply to a carrier \
             at the terminal to take a seat.",
        );
        return Vec::new();
    }
    if profile(ctx).hos.personal_travel.blocks_dispatch() {
        ctx.audio.play("ui/error");
        ctx.say(
            "You arrived on a personal road trip. Sleep or take time off here before opening the \
             dispatch board.",
        );
        return Vec::new();
    }
    // An application that came due since the terminal last looked is
    // approved before the board is drawn, so the board and the line agree.
    if let Some(line) = profile_mut(ctx).approve_border_authority_if_due(false) {
        ctx.save_profile();
        ctx.audio.play("ui/notify");
        ctx.say_with(line, Say::queued());
    }
    let (jobs, lever_note) = dispatch_board_jobs(ctx);
    let mut board_state = JobBoardState::new(ctx, jobs.clone());
    board_state.read_reposition_help(ctx);
    ctx.push_state(board_state);
    if !lever_note.is_empty() {
        // Queued behind the board announcement, which interrupts.
        ctx.say_with(lever_note, Say::queued());
    }
    jobs
}

/// Index of the longest load among those `eligible` allows: the row a
/// relayed or held load takes over, so the board keeps the size the
/// driver's level and standing earn. The first of equals wins.
pub(crate) fn farthest_slot(jobs: &[Job], eligible: impl Fn(&Job) -> bool) -> Option<usize> {
    jobs.iter()
        .enumerate()
        .filter(|(_, job)| eligible(job))
        .fold(None, |best: Option<(usize, f64)>, (i, job)| match best {
            Some((_, miles)) if miles >= job.distance_mi => best,
            _ => Some((i, job.distance_mi)),
        })
        .map(|(i, _)| i)
}

/// `(city key, miles, leg count)` for every city reachable from `city` on a
/// supported route: the board's own shared cache, so the relay and the
/// bobtail list never compute it twice.
pub(crate) fn board_candidates(world: &World, city: &str) -> Vec<(String, f64, usize)> {
    ff_core::models::jobs::reachable_cities(world, city)
}

/// Build the route lists a board in `city` needs on a background thread,
/// while the driver is still at the terminal: the first board in a new city
/// computed a route to every city on the map, then again from each relay
/// town, all on Enter (2026-09-28). The thread only fills shared caches, so
/// there is nothing to join; a board opened before it finishes computes what
/// it still needs itself.
pub(crate) fn warm_dispatch_board(world: &'static World, city: &str) {
    let city = city.to_string();
    let spawned = std::thread::Builder::new()
        .name("dispatch-warm".to_string())
        .spawn(move || ff_core::models::jobs::relay::warm_dispatch_routes(world, &city));
    if let Err(err) = spawned {
        log::warn!("Could not start the dispatch warm-up thread: {err}");
    }
}

/// The load dispatch relays onto a company driver's board when the board
/// here is thin (`ff_core::models::jobs::relay`), its deadhead paid at the
/// empty-mile rate, or an assigned reposition when nothing here or nearby
/// fits. None when the board here is good enough, for an owner-operator
/// (their "Bobtail to a nearby city" repositions them), and for a brand new
/// hire, whose first dispatch is always freight from this yard.
///
/// Seeded off the board's own cache key so the same board relays the same
/// load every time it is reopened, exactly like the rest of the cached
/// offers -- see dispatch_cache_key.
/// The seed a relay's candidate boards draw from: the dispatch board's own
/// cache key, so the towns it tests are the towns the board would.
pub(crate) fn relay_seed(p: &Profile) -> i64 {
    i64::from(crc32(
        py_repr_sorted_items(&dispatch_cache_key(p)).as_bytes(),
    ))
}

pub fn relay_load_for_board(
    ctx: &GameContext,
    key: &Value,
    local: &[Job],
    when: (f64, ff_core::sim::ferry::FerryClock),
) -> Option<Job> {
    let p = profile(ctx);
    let status = if p.business_status.is_empty() {
        COMPANY_DRIVER
    } else {
        p.business_status.as_str()
    };
    if is_owner_operator(status) {
        return None;
    }
    if p.career.deliveries < 1 {
        // A brand-new hire's first dispatch is freight from this yard, never
        // a deadhead -- no carrier repositions a driver it has not yet put a
        // load behind, and every new-career flow stays deterministic.
        return None;
    }
    let world = ctx.world;
    let seed = i64::from(crc32(py_repr_sorted_items(key).as_bytes()));
    let mut nearby = board_candidates(world, &p.current_city);
    nearby.sort_by(|a, b| a.1.total_cmp(&b.1));
    let endorsements: Vec<&str> = p.career.endorsements().into_iter().collect();
    let request = RelayRequest {
        here: &p.current_city,
        endorsements: &endorsements,
        level: p.career.level(),
        market: Some(&p.market),
        carrier_key: Some(&p.carrier_key),
        direct_freight: p.business_status == INDEPENDENT_AUTHORITY,
        seed,
        lane_authority: Some(p.lane_authority()),
    };
    // Nothing here the driver can take and nothing to relay: the carrier
    // sends the truck empty to the nearest city with a load for it.
    let stranded = !local.iter().any(|job| usable(job, &endorsements));
    relay_load(world, &request, local, &nearby)
        .map(|relay| relay.job)
        .or_else(|| stranded.then(|| fallback_reposition(world, &request, &nearby))?)
        .or_else(|| {
            let data = ff_core::data::ferries::ferries()?;
            stranded.then(|| {
                ff_core::models::jobs::relay::ferry_reposition(world, &request, data, when)
            })?
        })
}

/// FREIGHT_FATE_FORCE_DEST playtest lever: guarantee one load to the
/// forced destination on a freshly built board. Returns the spoken note.
fn add_forced_board_job(
    ctx: &GameContext,
    board: &mut JobBoard<'_>,
    jobs: &mut Vec<Job>,
) -> String {
    let dest = ctx
        .playtest_board_load_to
        .clone()
        .unwrap_or_else(forced_dispatch_destination);
    if dest.is_empty() {
        return String::new();
    }
    let world = ctx.world;
    let p = profile(ctx);
    // A facility by name ("SCI Cross Dock") stands for its city, and the
    // load is the one delivered to that facility.
    let facility = world.cities.iter().find_map(|(city_key, city)| {
        city.locations
            .iter()
            .find(|loc| loc.name.eq_ignore_ascii_case(dest.trim()))
            .map(|loc| (city_key.clone(), loc.id.clone()))
    });
    let key = match &facility {
        Some((city_key, _)) => city_key.clone(),
        None => resolve_city_forgiving(world, &dest),
    };
    if !world.cities.contains_key(&key) {
        return format!("Playtest lever: no city called {dest} to dispatch to.");
    }
    if key == world.resolve_city_key(&p.current_city) {
        return String::new();
    }
    let spoken = world.spoken_city(&key, Some(true));
    let delivers_here = |job: &Job| match &facility {
        Some((_, id)) => &job.destination_facility_id == id,
        None => world.resolve_city_key(&job.destination) == key,
    };
    if jobs.iter().any(delivers_here) {
        return format!("Playtest lever: the board already offers {spoken}.");
    }
    let spoken = match &facility {
        Some(_) => format!("{} in {spoken}", dest.trim()),
        None => spoken,
    };
    let endorsements: Vec<&str> = p.career.endorsements().into_iter().collect();
    // The board picks the receiver among the city's; a named facility is
    // drawn for until it comes up.
    let tries = if facility.is_some() { 200 } else { 1 };
    let job = (0..tries)
        .filter_map(|_| {
            board.offer_to(
                &p.current_city,
                &key,
                &endorsements,
                OfferOptions {
                    count: 0,
                    level: p.career.level(),
                    market: Some(&p.market),
                    carrier_key: Some(&p.carrier_key),
                    direct_freight: p.business_status == INDEPENDENT_AUTHORITY,
                    came_from: None,
                    lane_authority: Some(p.lane_authority()),
                    market_seed: p.market.seed as u64,
                    market_day: p.market.day,
                    home_city: &p.home_city,
                    home_terminal_city: &p.home_terminal_city,
                    hos_mode: &ctx.settings.hos_mode,
                    ..OfferOptions::default()
                },
            )
        })
        .find(delivers_here);
    let Some(job) = job else {
        return format!("Playtest lever: no supported dispatch from here to {spoken}.");
    };
    // The last row, every time, so a tester knows where to find it.
    jobs.push(job);
    format!("Playtest lever: added a load to {spoken} to the board.")
}

// -- hand-offs to screens other ports own ---------------------------------------------

/// A stand-in for a screen another port owns (main menu, settings, career
/// stats, the logbook, the setback notice, the driving school, the driving
/// state). One row, Escape pops it, so every flow through the terminal still
/// lands somewhere that speaks and can be left.
pub fn todo_state(name: &str) -> SimpleMenuState {
    SimpleMenuState::new(
        name,
        vec![
            MenuItem::new("Back", |s: &mut SimpleMenuState, ctx| s.go_back(ctx))
                .help("This screen arrives with its own port."),
        ],
    )
}

// The real constants, re-exported so the city screens' existing imports
// still resolve. They live with the drive that reads them.
pub use crate::states::driving_core::{DRIVE_PHASE_DELIVERY, DRIVE_PHASE_PICKUP};

/// What a loaded departure carries onto the road (`start_loaded_drive`):
/// the air-brake snapshot, the engine state, the speed-control session and
/// the refused trailer, restored onto the new `DrivingState` so the truck
/// leaves the dock exactly as it sat there.
#[derive(Debug, Clone, Default)]
pub struct LoadedDepartureResume {
    pub air_brake: Option<Value>,
    pub engine_on: bool,
    pub speed_control_armed: bool,
    pub speed_control_target_mph: Option<f64>,
    pub trailer_refused: bool,
    /// A team departure chosen at the shipper.
    pub team: Option<crate::states::driving_team::TeamMode>,
}

/// The line spoken (interrupting) once the trip snapshot is saved, just
/// before the driving state takes the screen.
pub enum LaunchAnnouncement {
    /// Spoken as-is.
    Line(String),
    /// `start_loaded_drive`: `lead` + `route_departure_summary` +
    /// `driving.trip.next_navigation_context()` + the engine tail; see
    /// [`loaded_departure_line`].
    LoadedDeparture { lead: String },
}

/// Everything dispatch hands the driving state: the Python
/// `DrivingState(ctx, job, route, phase=..., trip_seed=...)` call plus the
/// snapshot-and-announce that followed it at every call site.
pub struct DrivingLaunch {
    pub job: Job,
    pub route: Route,
    pub trip_seed: Option<i64>,
    /// `DRIVE_PHASE_PICKUP` for the deadhead to the shipper,
    /// `DRIVE_PHASE_DELIVERY` otherwise.
    pub phase: &'static str,
    pub start_hour: Option<f64>,
    /// Set only by `start_loaded_drive`.
    pub resume: Option<LoadedDepartureResume>,
    pub announcement: LaunchAnnouncement,
    /// The drive to the port, carried onto the drive from the far port.
    pub ferry_carry: Option<FerryCarry>,
}

/// What a ferry load's drive to the port hands the drive from the far
/// port: the truck as it was parked, and the load's running ledger (tolls,
/// tickets, the wear it started with), so the settlement reads the whole
/// load and not only the road after the crossing.
pub struct FerryCarry {
    pub truck: ff_core::sim::vehicle::TruckState,
    pub tolls: Vec<ff_core::sim::trip_models::TollCharge>,
    pub speeding_tickets: i64,
    pub ticket_fines_paid: f64,
    pub jake_zone_fines: i64,
    pub jake_fines_paid: f64,
    pub start_damage: f64,
    pub start_tire_wear: f64,
    pub start_brake_wear: f64,
    pub start_engine_wear: f64,
    pub drove_automatic: bool,
}

impl FerryCarry {
    pub fn from_drive(d: &DrivingState) -> Self {
        FerryCarry {
            truck: d.trip.truck.clone(),
            tolls: d.trip.toll_charges.clone(),
            speeding_tickets: d.speeding_tickets,
            ticket_fines_paid: d.ticket_fines_paid,
            jake_zone_fines: d.jake_zone_fines,
            jake_fines_paid: d.jake_fines_paid,
            start_damage: d.start_damage,
            start_tire_wear: d.start_tire_wear,
            start_brake_wear: d.start_brake_wear,
            start_engine_wear: d.start_engine_wear,
            drove_automatic: d.drove_automatic,
        }
    }

    fn apply(self, d: &mut DrivingState) {
        d.trip.truck = self.truck;
        d.trip.toll_charges = self.tolls;
        d.speeding_tickets = self.speeding_tickets;
        d.ticket_fines_paid = self.ticket_fines_paid;
        d.jake_zone_fines = self.jake_zone_fines;
        d.jake_fines_paid = self.jake_fines_paid;
        d.start_damage = self.start_damage;
        d.start_tire_wear = self.start_tire_wear;
        d.start_brake_wear = self.start_brake_wear;
        d.start_engine_wear = self.start_engine_wear;
        d.drove_automatic = self.drove_automatic;
    }
}

impl DrivingLaunch {
    pub fn new(
        job: Job,
        route: Route,
        phase: &'static str,
        announcement: LaunchAnnouncement,
    ) -> Self {
        DrivingLaunch {
            job,
            route,
            trip_seed: None,
            phase,
            start_hour: None,
            resume: None,
            announcement,
            ferry_carry: None,
        }
    }
}

/// The departure line of `start_loaded_drive`: `lead`, the route summary,
/// the trip's first navigation context, and either "Departing now." or the
/// start-up instructions.
pub fn loaded_departure_line(
    ctx: &GameContext,
    lead: &str,
    route: &Route,
    engine_on: bool,
) -> String {
    // Never "Departing now" over a dead engine: a driver who shut down at the
    // shipper leaves on a real start-up, and the line has to say so or the
    // truck simply sits there in silence.
    // A dead engine is the At the wheel line's to explain; it follows at
    // once with the key that starts it.
    let tail = if engine_on { " Departing now." } else { "" };
    // The stop this run needs before the road, so the driver can plan it
    // instead of meeting it as a countdown (player report, 2026-10-17).
    let line = format!(
        "{lead}{} {}{tail}",
        crate::states::city_pickup::route_departure_summary(route, &ctx.settings),
        board::briefing::departure_briefing(ctx, route, false)
    );
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Hand the wheel to the driving state.
///
/// Python, at every call site: build the `DrivingState`, restore what
/// `resume` carries onto it, `profile.active_trip = driving.snapshot()`,
/// `save_profile()`, speak the announcement with `interrupt=True`, push the
/// state. The caller has already cleared `dispatch_board_cache` where the
/// Python did.
pub fn launch_driving(ctx: &mut GameContext, launch: DrivingLaunch) {
    let DrivingLaunch {
        mut job,
        route,
        trip_seed,
        phase,
        start_hour,
        resume,
        announcement,
        ferry_carry,
    } = launch;
    // The board may have been cached before this shift's hours were spent,
    // and the pickup or deadhead can consume a duty window after acceptance.
    // Reconcile the deadline once, at the loaded departure, against the route
    // and legal hours the driver actually has. Resuming a snapshot does not
    // pass through this function, so a save cannot grant a fresh deadline.
    // The drive from the far port keeps the deadline the booking set: the
    // crossing and the road to it are already spent.
    let crossed = job.ferry.as_ref().is_some_and(|f| f.crossed());
    let deadline_note = if phase == DRIVE_PHASE_DELIVERY && !crossed && !job.personal_road_trip {
        let clock = limits(&ctx.settings.hos_mode)
            .is_some()
            .then(|| &profile(ctx).hos);
        let fair = departure_deadline_hours(
            &job,
            route.miles(),
            ACTIVE_TRIP_FAIRNESS_SLACK,
            Some(&route),
            Some(ctx.world),
            clock,
        );
        let fair = round_py_n(fair, 1);
        if fair > job.deadline_game_h {
            let extra_rest = !job.team
                && clock.is_some_and(|clock| {
                    plan_hos(route.miles(), Some(&route), Some(ctx.world), Some(clock)).sleeps
                        > plan_hos(route.miles(), Some(&route), Some(ctx.world), None).sleeps
                });
            job.deadline_game_h = fair;
            job.deadline_covers_rest |= extra_rest;
            // The departure briefing already names the sleep.
            format!(
                " Deadline extended to {} hours.",
                fmt_f(job.deadline_game_h, 1)
            )
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    // The line needs the route, and the drive takes it by value, so build
    // what the summary reads before handing the route over.
    let route_for_line = route.clone();
    let trip_seed = trip_seed.or(ctx.drive_seed);
    let mut driving = DrivingState::new(ctx, job, route, trip_seed, phase, start_hour);
    if let Some(carry) = ferry_carry {
        carry.apply(&mut driving);
    }
    // The co-driver the dock offered rides in the sleeper for the whole
    // load, even when the player leaves at the wheel. Judged again on the
    // road, a full night's rest made the rest of the load one shift and
    // they dropped off the pause menu (player report, 2026-11-09).
    if driving.team_at_departure(ctx) {
        driving.ensure_team(ctx);
    }
    if let Some(resume) = &resume {
        // A trailer the driver refused at the shipper must not follow them
        // onto the road: the scale house has to find the box they are
        // actually pulling.
        driving.trailer_refused = resume.trailer_refused;
        driving
            .trip
            .truck
            .restore_air_brake_snapshot(resume.air_brake.as_ref().unwrap_or(&Value::Null), true);
        if resume.engine_on {
            driving.trip.truck.start_engine();
        }
        driving.restore_speed_control_session(
            ctx,
            resume.speed_control_armed,
            resume.speed_control_target_mph,
        );
        driving.pending_team = resume.team;
    }
    // The truck is driving out, so it has left any impound lot a police tow
    // put it in: a deadhead, reposition, bobtail or loaded leg that is
    // later abandoned must not come back "parked at an impound lot".
    if profile(ctx).parked_facility == ff_core::models::home_base::IMPOUND_LOT_FACILITY {
        profile_mut(ctx).parked_facility.clear();
    }
    let snapshot = driving.snapshot(ctx);
    profile_mut(ctx).active_trip = Some(snapshot);
    ctx.save_profile();
    let line = match announcement {
        LaunchAnnouncement::Line(line) => line,
        LaunchAnnouncement::LoadedDeparture { lead } => {
            let engine_on = resume.as_ref().is_some_and(|r| r.engine_on);
            match resume.as_ref().and_then(|r| r.team) {
                // The co-driver starts the truck; the player hears who it is.
                Some(_) => {
                    let pairing =
                        crate::states::driving_team::handover::job_pairing(ctx, &driving.job);
                    let carrier = ff_core::models::career::carrier_name_of(profile(ctx));
                    // Your own hours and the tank, as on a solo departure,
                    // without the solo driver's sleep plan.
                    let line = format!(
                        "{} {lead}{} {} {} takes the wheel.",
                        ff_core::models::co_driver::pairing_line(&pairing, &carrier),
                        crate::states::city_pickup::route_departure_summary(
                            &route_for_line,
                            &ctx.settings
                        ),
                        board::briefing::departure_briefing(ctx, &route_for_line, true),
                        pairing.co_driver.name
                    );
                    // An empty briefing leaves a double space behind.
                    line.split_whitespace().collect::<Vec<_>>().join(" ")
                }
                None => {
                    let mut line = loaded_departure_line(ctx, &lead, &route_for_line, engine_on);
                    if driving.trip.truck.reefer_on && driving.trip.truck.cargo_needs_reefer() {
                        line.push(' ');
                        line.push_str(
                            &driving
                                .trip
                                .truck
                                .reefer_running_announcement(ctx.settings.imperial()),
                        );
                    }
                    line
                }
            }
        }
    };
    ctx.say(&format!("{line}{deadline_note}"));
    ctx.push_state(driving);
    if ctx.controller.device() == TOUCH && !ctx.settings.touch_practice_offered {
        ctx.settings.touch_practice_offered = true;
        if let Err(e) = ctx.settings.save() {
            log::warn!("could not save touch practice offer setting: {e}");
        }
        ctx.push_state(TouchPracticeOfferState::new());
    }
}

// -- menu plumbing --------------------------------------------------------------------

/// The base `MenuState.enter`: rebuild the rows keeping the cursor, play
/// the open sound, announce. For screens whose `enter` does work first.
pub(crate) fn base_menu_enter<S: Menu>(menu: &mut S, ctx: &mut GameContext) {
    menu.refresh(ctx, true);
    if let Some(key) = menu.menu().open_sound_key.clone() {
        ctx.audio.play(&key);
    }
    menu.announce_entry(ctx);
}

/// The base `MenuState.current_help`, for screens that prefix it.
pub(crate) fn base_menu_current_help<S: Menu>(menu: &S, ctx: &GameContext) -> String {
    let core = menu.menu();
    if core.items.is_empty() {
        return core.intro(ctx);
    }
    let item = &core.items[core.index];
    let help = item.help_text(menu, ctx);
    if help.is_empty() {
        format!("{}.", item.text(menu, ctx))
    } else {
        help
    }
}

/// Python `int(x)` for a game-hours float, for the weather seed.
pub(crate) fn game_hours_int(hours: f64) -> i64 {
    py_int(hours)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleeps_needed_counts_whole_rests() {
        assert_eq!(sleeps_needed(5.0, 11.0, 11.0), 0);
        assert_eq!(sleeps_needed(12.0, 11.0, 11.0), 1);
        assert_eq!(sleeps_needed(25.0, 3.0, 11.0), 2);
    }

    #[test]
    fn an_independents_board_cache_key_is_their_own() {
        // A board cached under the old key (no `own_freight`) never matches
        // an independent's key, so it is drawn again on opening.
        let mut p = Profile::named_in("Indie", "seattle_wa_us");
        p.carrier_key = "chatanika_freight".to_string();
        assert!(dispatch_cache_key(&p).get("own_freight").is_none());
        p.set_business_stage(ff_core::models::business_stage::BusinessStage::OwnAuthority);
        assert_eq!(
            dispatch_cache_key(&p).get("own_freight"),
            Some(&Value::from(true))
        );
    }

    #[test]
    fn cache_key_repr_matches_python() {
        let mut key = Map::new();
        key.insert("city".into(), Value::from("chicago_il_us"));
        key.insert("authority_readiness".into(), Value::from(false));
        key.insert("endorsements".into(), Value::Array(vec![]));
        key.insert("level".into(), Value::from(1));
        assert_eq!(
            py_repr_sorted_items(&Value::Object(key)),
            "[('authority_readiness', False), ('city', 'chicago_il_us'), ('endorsements', []), ('level', 1)]"
        );
    }
}
