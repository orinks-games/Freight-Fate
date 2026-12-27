//! Pickup facility and route-planning states for terminal dispatches (port
//! of `freight_fate/states/city_pickup.py`).

use crate::states::base::default_handle_event;
use crate::states::driving_core::{
    FacilityEngine, DOCKING_MAX_MPH, FACILITY_ENGINE_SHUT_DOWN_ITEM, FACILITY_ENGINE_START_ITEM,
};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

use ff_core::ambient_bed::BedClaim;
use ff_core::data::lcv_turnpikes::{
    cargo_requires_lcv_turnpike, filter_lcv_turnpike_routes, LCV_TURNPIKE_REROUTE_NOTE,
    LCV_TURNPIKE_ROUTE_REFUSAL,
};
use ff_core::data::national_network::{
    cargo_requires_national_network, city_key_outside_lower_48, city_outside_lower_48,
    filter_staa_doubles_routes, route_outside_lower_48, STAA_DOUBLES_CORRIDOR_REFUSAL,
    STAA_DOUBLES_REROUTE_NOTE, STAA_DOUBLES_ROUTE_REFUSAL,
};
use ff_core::data::seasonal_weight::{seasonal_gvw_cap_kg, strictest_on_route};
use ff_core::data::world::World;
use ff_core::data::world_models::Route;
use ff_core::models::border_freight::paperwork_wait_line;
use ff_core::models::business_constants::is_owner_operator;
use ff_core::models::dispatch_policy::dispatch_policy;
use ff_core::models::doubles::{doubles_hook_extra_min, doubles_hook_text, is_doubles_cargo};
use ff_core::models::freight_handling::FreightHandling;
use ff_core::models::jobs::{job_from_payload, job_payload, plan_hos, route_drive_hours, Job};
use ff_core::models::trailer_yard::{
    pickup_plan, replacement_trailer, PickupPlan, TrailerUnit, TRAILER_SWAP_MIN,
};
use ff_core::music::{select_menu_music_sequence, MenuMusicProfile};
use ff_core::pyfmt::{fmt_f, fmt_grouped, round_py_n};
use ff_core::settings::Settings;
use ff_core::sim::hos::{limits, HosClock};
use ff_core::sim::livestock::LIVESTOCK_CARGO_KEY;
use ff_core::sim::real_weather_alerts::{route_option_weather_note, warm_route_alerts};
use ff_core::sim::route_forecast::{forecast_line, StateStretch};
use ff_core::sim::route_roadwork::{
    choose_dispatch_route, dispatch_route_line, route_option_note, route_planning_note,
    route_state_keys, DispatchRouting,
};
use ff_core::sim::season::{adjust_for_calendar, real_clock_game_hours, temperature_c};
use ff_core::sim::surge::{liquid_load_for, LiquidCargo};
use ff_core::sim::trip_traffic::TrafficProvider;
use ff_core::sim::vehicle::{TrailerSet, TruckState, KG_PER_TON};
use ff_core::sim::weather::WeatherSystem;
use ff_core::sim::weather_service::WeatherService;

use crate::app::GameContext;
use crate::audio::facility_ambient_key;
use crate::bindings::{MenuCommand, TouchForm};
use crate::discord_presence::PresenceState;
use crate::impl_state_for_menu;
use crate::meaningful_play::MeaningfulPlayReason;
use crate::states::base::{InputEvent, Key, Menu, MenuCore, MenuItem, TimedMessageState};
use crate::states::city::{
    base_menu_enter, dispatch_calendar_hours, launch_driving, profile, profile_mut, CityMenuState,
    DrivingLaunch, LaunchAnnouncement, LoadedDepartureResume, DRIVE_PHASE_DELIVERY,
};
use crate::states::dock_weather::{DockPrecipitation, DockRain};
use crate::states::driving_team::TeamMode;
use crate::states::main_menu::MainMenuState;

pub const PICKUP_CHECK_IN_MIN: f64 = 15.0;
pub const PICKUP_LOADING_MIN: f64 = 60.0;
pub const SEASONAL_WEIGHT_REROUTE_NOTE: &str =
    "Routes where spring weight limits would make this load overweight are not offered.";

/// Whether this job's pickup facility is still in the world data.
///
/// A dispatch board is cached into the save, so it can outlive the world the
/// offers were built from: an update that renames or retires a facility
/// leaves a job nobody can be sent to. Accepting one is the only place that
/// resolves the pickup facility, so this is what stands between a stale save
/// and a hard failure there.
pub fn job_origin_exists(job: &Job, world: &World) -> bool {
    if job.bobtail {
        // A reposition's origin is a synthetic company yard, never a real
        // facility -- there is nothing here for a data update to retire. A
        // route that stops existing is instead handled gracefully at accept
        // time (BobtailDestState._start, JobBoardState._accept_reposition).
        return true;
    }
    world
        .facility_location(&job.origin, &job.origin_location)
        .is_ok()
}

/// What Escape does on the pickup screen, on the help of the row focus
/// opens on.
const PICKUP_ESCAPE_HELP: &str = "Escape repeats the pickup status.";

/// The keyword arguments of `pickup_snapshot`, each with its Python default.
#[derive(Debug, Clone, Default)]
pub struct PickupSnapshotOptions {
    pub checked_in: bool,
    pub loaded: bool,
    pub air_brake: Option<Value>,
    pub engine_on: bool,
    pub speed_control_armed: bool,
    pub speed_control_target_mph: Option<f64>,
    pub trailer_refused: bool,
}

pub fn pickup_snapshot(job: &Job, opts: &PickupSnapshotOptions) -> Map<String, Value> {
    pickup_snapshot_with_weather(job, opts, None)
}

pub(crate) fn pickup_snapshot_with_weather(
    job: &Job,
    opts: &PickupSnapshotOptions,
    precipitation: Option<DockPrecipitation>,
) -> Map<String, Value> {
    let mut data = Map::new();
    data.insert("kind".into(), Value::from("pickup"));
    data.insert("job".into(), Value::Object(job_payload(job)));
    data.insert("checked_in".into(), Value::from(opts.checked_in));
    data.insert("loaded".into(), Value::from(opts.loaded));
    data.insert("trailer_refused".into(), Value::from(opts.trailer_refused));
    data.insert("engine_on".into(), Value::from(opts.engine_on));
    data.insert(
        "speed_control_armed".into(),
        Value::from(opts.speed_control_armed),
    );
    data.insert(
        "speed_control_target_mph".into(),
        match opts.speed_control_target_mph {
            Some(v) => json!(v),
            None => Value::Null,
        },
    );
    if let Some(air_brake) = &opts.air_brake {
        data.insert("air_brake".into(), air_brake.clone());
    }
    if let Some(precipitation) = precipitation {
        data.insert("dock_precipitation".into(), json!(precipitation));
    }
    data
}

/// `clock` is the driver's hours now, when hours of service are enforced:
/// mid-shift, a fresh clock left out the sleep the law would force. A team
/// load (`team`) changes drivers where a solo driver sleeps, so its plan
/// names no sleep.
pub fn route_planning_summary(route: &Route, clock: Option<&HosClock>, team: bool) -> String {
    let mut plan = plan_hos(route.miles(), Some(route), None, clock);
    if team {
        plan.sleeps = 0;
    }
    let hos_summary = plan.summary();
    let usable = route.accessible_stop_details(false);
    let fuel_stops = usable
        .iter()
        .filter(|stop| stop.actions.iter().any(|a| a == "fuel"))
        .count();
    let sleep_stops = usable
        .iter()
        .filter(|stop| stop.actions.iter().any(|a| a == "sleep"))
        .count();
    // The HOS line already names the sleep stops when it names any.
    let sleep_text = if plan.has_stop_coverage() || sleep_stops == 0 {
        String::new()
    } else {
        format!(" Sleep stops: {sleep_stops}.")
    };
    let tolls = route.estimated_tolls();
    let toll_text = if tolls > 0.0 {
        format!(
            " Estimated tolls, carrier-paid, {} dollars.",
            fmt_grouped(tolls, 0)
        )
    } else {
        String::new()
    };
    format!(
        "{hos_summary} Fuel stops: {fuel_stops}.{sleep_text}{toll_text} Terrain: {}.",
        route.terrain_summary()
    )
}

/// Ask the state 511 feeds and the Weather Service now for what lies on a
/// load's route, so the answers are in the providers' caches by the time
/// dispatch chooses the lane at the pickup. Never blocks: the providers
/// fetch in the background and this returns at once. Nothing happens with
/// both live sources off.
pub fn warm_route_feeds(ctx: &mut GameContext, origin: &str, destination: &str) {
    let traffic = ctx.real_traffic_provider_arc();
    let alerts = ctx.weather_alerts_provider_arc();
    if traffic.is_none() && alerts.is_none() {
        return;
    }
    let Ok(routes) = ctx.world.supported_route_options(origin, destination, 3) else {
        return;
    };
    let mut seen: HashSet<String> = HashSet::new();
    for route in &routes {
        if let Some(traffic) = &traffic {
            for state in route_state_keys(route) {
                if seen.insert(state.clone()) {
                    traffic.fetch_construction(&state);
                }
            }
        }
        if let Some(alerts) = &alerts {
            warm_route_alerts(route, alerts, ctx.world);
        }
    }
}

/// Dispatch's ranking of the route options against the 511 construction
/// reports and the Weather Service warnings it can see. With both live
/// sources off the order is the world's.
fn dispatch_routing(ctx: &mut GameContext, routes: &[Route]) -> DispatchRouting {
    let provider = ctx.real_traffic_provider_arc();
    let provider: Option<&dyn TrafficProvider> =
        provider.as_deref().map(|p| p as &dyn TrafficProvider);
    let alerts = ctx.weather_alerts_provider_arc();
    choose_dispatch_route(routes, provider, alerts.as_deref(), ctx.world)
}

pub fn route_departure_summary(route: &Route, settings: &Settings) -> String {
    let tolls = route.estimated_tolls();
    let toll_text = if tolls > 0.0 {
        format!(" Carrier toll estimate {} dollars.", fmt_grouped(tolls, 0))
    } else {
        String::new()
    };
    // Under a mile (a ferry town's shipper beside the terminal) the whole
    // number read "0 miles".
    let distance_text = if route.miles() < 1.0 {
        settings.short_distance_text(route.miles())
    } else {
        settings.distance_text(route.miles(), false)
    };
    format!(
        "Loaded trip is {} \
         via {}.{toll_text}",
        distance_text,
        route.highways().join(", then ")
    )
}

/// The keyword arguments of `start_loaded_drive`.
#[derive(Debug, Clone, Default)]
pub struct LoadedDriveOptions {
    pub air_brake: Option<Value>,
    pub engine_on: bool,
    pub speed_control_armed: bool,
    pub speed_control_target_mph: Option<f64>,
    pub lead: String,
    pub trailer_refused: bool,
    /// The co-driver takes the wheel from the dock.
    pub team: Option<TeamMode>,
}

/// Build the loaded delivery trip and depart, narrating `lead` first.
///
/// Shared by the player-chosen route path (`RouteSelectState`) and the
/// dispatch-assigned route path so air-brake, engine, and speed-control
/// snapshots carry over identically on both.
pub fn start_loaded_drive(ctx: &mut GameContext, job: Job, route: Route, opts: LoadedDriveOptions) {
    start_loaded_drive_with_rain(ctx, job, route, opts, &mut None);
}

fn start_loaded_drive_with_rain(
    ctx: &mut GameContext,
    job: Job,
    route: Route,
    opts: LoadedDriveOptions,
    dock_rain: &mut Option<DockRain>,
) {
    // Backstop: a CDL pulled since the load was accepted keeps the truck at
    // the dock. The drive that pulled it already ends on the shoulder, so
    // this only catches a career that reached the dock some other way.
    if let Some(line) = crate::states::city::cdl_drive_refusal(ctx) {
        ctx.audio.play("ui/error");
        ctx.say(&line);
        return;
    }
    let mut launch = DrivingLaunch::new(
        job,
        route,
        DRIVE_PHASE_DELIVERY,
        LaunchAnnouncement::LoadedDeparture { lead: opts.lead },
    );
    // A trailer the driver refused at the shipper must not follow them onto the
    // road: the scale house has to find the box they are actually pulling.
    launch.resume = Some(LoadedDepartureResume {
        air_brake: opts.air_brake,
        engine_on: opts.engine_on,
        speed_control_armed: opts.speed_control_armed,
        speed_control_target_mph: opts.speed_control_target_mph,
        trailer_refused: opts.trailer_refused,
        team: opts.team,
    });
    ctx.mark_meaningful_play(MeaningfulPlayReason::DriveStarted);
    DockRain::stop(dock_rain, ctx);
    launch_driving(ctx, launch);
}

// -- the facility engine kill switch ------------------------------------------------

/// Bring a running engine's idle back under a facility menu.
///
/// Arriving at a shipper or receiver replaces the drive, and leaving the
/// drive silences the world, engine loop included. A running engine then
/// idled in silence, and "Shut down the engine" had no loop to stop, so it
/// made no sound at all (tester report, 2026-09-28). No ignition crank: the
/// engine never stopped.
pub fn sync_facility_engine_audio(ctx: &mut GameContext, truck: &TruckState) {
    if truck.engine_on && !ctx.audio.engine_running() {
        ctx.audio.engine_start_with(false);
        ctx.audio.set_engine_rpm_with(truck.specs.idle_rpm, 0.0);
    }
}

// -- PickupFacilityState ---------------------------------------------------------------

/// The keyword arguments of `PickupFacilityState.__init__`, each with its
/// Python default. `truck` stands in for the `driving=` argument: the
/// arriving drive hands over the truck it was driving (plus its speed
/// control session) rather than a fresh one built from the profile.
#[derive(Debug, Default)]
pub struct PickupOptions {
    pub checked_in: bool,
    pub loaded: bool,
    pub truck: Option<TruckState>,
    pub air_brake: Option<Value>,
    pub engine_on: bool,
    pub speed_control_armed: bool,
    pub speed_control_target_mph: Option<f64>,
    pub announce_speed_control_status: bool,
    pub trailer_refused: bool,
    /// The drive's "Pulling into" line just named the facility.
    pub pulled_in: bool,
}

pub struct PickupFacilityState {
    menu: MenuCore<Self>,
    pub job: Job,
    pub checked_in: bool,
    pub loaded: bool,
    /// A refused trailer is a decision the driver made, so it has to survive
    /// a save and follow them onto the road -- otherwise the walk-around is
    /// theatre and the inspector still writes up the box they refused.
    trailer_refused: bool,
    offer_refusal: bool,
    /// Gallons idled away at this facility, reported once when the load is
    /// on. Deliberately not saved: it is a line about the wait just served,
    /// not a running total the driver has to carry.
    idle_gallons: f64,
    just_loaded: bool,
    /// Until the first announcement: the pull-in line already named the
    /// facility, so the menu opens on its first row.
    pulled_in: bool,
    pub announce_speed_control_status: bool,
    pub truck: TruckState,
    pub speed_control_armed: bool,
    pub speed_control_target_mph: Option<f64>,
    /// Set by a team row just before departing; the plain row clears it.
    pub(crate) team_departure: Option<TeamMode>,
    /// This screen's hold on the dock bed, while it is the holder's.
    ambience: Option<BedClaim>,
    dock_precipitation: Option<DockPrecipitation>,
    dock_rain: Option<DockRain>,
}

impl PickupFacilityState {
    pub fn new(ctx: &GameContext, job: Job, opts: PickupOptions) -> Self {
        let truck = match opts.truck {
            Some(truck) => truck,
            None => {
                let p = profile(ctx);
                let mut truck = TruckState::new(p.truck_specs());
                p.load_truck_condition(&mut truck);
                truck.restore_air_brake_snapshot(
                    opts.air_brake.as_ref().unwrap_or(&Value::Null),
                    true,
                );
                if opts.engine_on {
                    truck.start_engine();
                }
                truck
            }
        };
        PickupFacilityState {
            menu: MenuCore::new("Pickup facility")
                .with_open_sound(Some("facility/dock_gate"))
                .with_intro_help(
                    "Check in, then load cargo with the truck stopped. Escape repeats the \
                     pickup status.",
                ),
            job,
            checked_in: opts.checked_in,
            loaded: opts.loaded,
            trailer_refused: opts.trailer_refused,
            offer_refusal: false,
            idle_gallons: 0.0,
            just_loaded: false,
            pulled_in: opts.pulled_in,
            announce_speed_control_status: opts.announce_speed_control_status,
            truck,
            speed_control_armed: opts.speed_control_armed,
            speed_control_target_mph: opts.speed_control_target_mph,
            team_departure: None,
            ambience: None,
            dock_precipitation: None,
            dock_rain: None,
        }
    }

    pub(crate) fn with_dock_precipitation(mut self, precipitation: DockPrecipitation) -> Self {
        self.dock_precipitation = Some(precipitation);
        self
    }

    /// `from_snapshot`: rebuild a pickup from its save record, or None when
    /// the record does not parse.
    pub fn from_snapshot(ctx: &GameContext, data: &Value) -> Option<Self> {
        let data = data.as_object()?;
        let job = job_from_payload(data.get("job")?.as_object()?)?;
        let target = data.get("speed_control_target_mph").and_then(Value::as_f64);
        let flag = |key: &str| data.get(key).and_then(Value::as_bool).unwrap_or(false);
        let mut state = Self::new(
            ctx,
            job,
            PickupOptions {
                checked_in: flag("checked_in"),
                loaded: flag("loaded"),
                truck: None,
                air_brake: data.get("air_brake").cloned(),
                engine_on: flag("engine_on"),
                speed_control_armed: flag("speed_control_armed"),
                speed_control_target_mph: target,
                announce_speed_control_status: true,
                trailer_refused: flag("trailer_refused"),
                pulled_in: false,
            },
        );
        state.dock_precipitation = data
            .get("dock_precipitation")
            .and_then(|value| serde_json::from_value(value.clone()).ok());
        Some(state)
    }

    pub fn facility(&self) -> String {
        self.job.origin_facility_text()
    }

    pub fn trailer_refused(&self) -> bool {
        self.trailer_refused
    }

    /// Facility time is engine time, if the driver leaves it running.
    ///
    /// Check-in, a trailer swap and an hour on the dock never pass through
    /// the per-frame loop that burns fuel, so an idling truck used to sit
    /// there for free -- which left the kill switch with nothing to be worth
    /// (Jake, 2026-08-17). Same idle rate the road charges, ~0.8 gallons an
    /// hour, so shutting down is the driver's call and not a scolding.
    fn charge_facility_idle(&mut self, minutes: f64) {
        self.idle_gallons += self.truck.burn_idle_fuel_over_game_time(minutes * 60.0);
    }

    fn speed_control_pause_text(&self, ctx: &GameContext) -> String {
        if !self.speed_control_armed {
            return String::new();
        }
        let target = match self.speed_control_target_mph {
            Some(mph) => ctx.settings.speed_text(mph),
            None => "the posted limit when the open road begins".to_string(),
        };
        format!(" Cruise paused, set {target}.")
    }

    /// The pre-trip on the trailer, done on purpose rather than to you.
    ///
    /// A defect on a hooked trailer used to surface only when an inspector
    /// found it, which for a blind driver meant the walk-around was something
    /// that happened to them at a scale house. It is a deliberate action now:
    /// walk the trailer, hear what is wrong with it, and decide.
    ///
    /// A defect found here can be refused -- the yard swaps the box, which
    /// costs the time a swap really costs and hands the problem back to the
    /// people whose problem it is.
    pub fn walk_around(&mut self, ctx: &mut GameContext) {
        let plan = self.pickup_plan(ctx);
        let Some(trailer) = plan.trailer.as_ref() else {
            ctx.say(
                "Nothing to walk around yet. The shipper is loading the trailer you came in with.",
            );
            return;
        };
        if self.trailer_refused {
            ctx.audio.play("ui/notify");
            let described = self
                .swapped_trailer(ctx)
                .map(|t| t.describe())
                .unwrap_or_default();
            ctx.say(&format!(
                "You already had the yard swap that one. {described} \
                 It checks out."
            ));
            return;
        }
        let Some(defect) = trailer.defect() else {
            ctx.audio.play("ui/notify");
            // One whole sentence per case: a line assembled from a verb
            // fragment cannot be translated.
            ctx.say(&if is_doubles_cargo(self.job.cargo.key) {
                format!(
                    "{}, both trailers and the converter dolly, check out.{}",
                    crate::states::city::py_capitalize(&trailer.spoken_name()),
                    self.tank_walk_around_clause()
                )
            } else {
                format!(
                    "{} checks out.{}",
                    crate::states::city::py_capitalize(&trailer.spoken_name()),
                    self.tank_walk_around_clause()
                )
            });
            return;
        };
        ctx.audio.play("ui/warning");
        let name = crate::states::city::py_capitalize(&trailer.spoken_name());
        ctx.say(&format!(
            "{name}: {defect}, {}. Take it, and an inspector can write you up for it at the first weigh station. \
             Refuse for a swap, about {} minutes.{}",
            trailer.condition_text(),
            fmt_f(TRAILER_SWAP_MIN, 0),
            self.tank_walk_around_clause()
        ));
        // The badge is for finding it: awarded at the hook, it announced the
        // write-up before the driver had looked, and to drivers who never did.
        ctx.award_achievement("hooked_a_bad_one");
        self.offer_refusal = true;
        self.refresh(ctx, false);
    }

    /// What the walk-around tells you about a tank you cannot see into.
    ///
    /// The one place fill level and tank type belong in speech: they are
    /// fixed for the whole run and they decide everything about how it will
    /// drive. Once the wheels are turning the audio carries it instead.
    fn tank_walk_around_clause(&self) -> String {
        let Some(liquid) = liquid_load_for(
            Some(self.job.cargo as &dyn LiquidCargo),
            self.job.weight_tons,
        ) else {
            return String::new();
        };
        let behaviour = if liquid.baffled {
            "The baffles calm the surge after a couple of swings, but it still pushes a moment after you brake."
        } else {
            "Smooth bore, nothing in there slows it down."
        };
        format!(
            " The tank is {}, {}. {behaviour}",
            liquid.describe_fill(),
            liquid.describe_tank()
        )
    }

    pub fn refuse_trailer(&mut self, ctx: &mut GameContext) {
        let facility = self.facility();
        let (start, end) = {
            let p = profile_mut(ctx);
            let start = p.game_hours;
            p.game_hours += TRAILER_SWAP_MIN / 60.0;
            let end = p.game_hours;
            p.duty_log
                .record("on_duty_not_driving", start, end, &facility, "trailer swap");
            p.hos.on_duty(TRAILER_SWAP_MIN);
            (start, end)
        };
        crate::states::city::city_on_duty_fatigue(ctx, start, end);
        self.charge_facility_idle(TRAILER_SWAP_MIN);
        self.trailer_refused = true;
        self.offer_refusal = false;
        self.save_state(ctx);
        self.refresh(ctx, false);
        ctx.audio.play("ui/notify");
        ctx.award_achievement("refused_the_trailer");
        let described = self
            .swapped_trailer(ctx)
            .map(|t| t.describe())
            .unwrap_or_default();
        ctx.say(&format!(
            "Refused, and the yard brings another. {described} The swap cost {} minutes.",
            fmt_f(TRAILER_SWAP_MIN, 0)
        ));
    }

    /// The clean box the yard brings out when a defect is refused.
    pub fn swapped_trailer(&self, ctx: &GameContext) -> Option<TrailerUnit> {
        let plan = self.pickup_plan(ctx);
        replacement_trailer(&self.job, plan.trailer.as_ref())
    }

    /// The trailer actually under the truck, swap included.
    pub fn hooked_trailer(&self, ctx: &GameContext) -> Option<TrailerUnit> {
        if self.trailer_refused {
            return self.swapped_trailer(ctx);
        }
        self.pickup_plan(ctx).trailer
    }

    fn save_state(&mut self, ctx: &mut GameContext) {
        let snapshot = pickup_snapshot_with_weather(
            &self.job,
            &PickupSnapshotOptions {
                checked_in: self.checked_in,
                loaded: self.loaded,
                trailer_refused: self.trailer_refused,
                air_brake: Some(self.truck.air_brake_snapshot()),
                engine_on: self.truck.engine_on,
                speed_control_armed: self.speed_control_armed,
                speed_control_target_mph: self.speed_control_target_mph,
            },
            self.dock_precipitation,
        );
        let p = profile_mut(ctx);
        p.store_truck_condition(&self.truck);
        p.active_trip = Some(Value::Object(snapshot));
        ctx.save_profile();
    }

    fn pickup_wait_h(&self, ctx: &GameContext) -> Option<f64> {
        if self.checked_in || self.loaded {
            return None;
        }
        let wait_h = self.job.pickup_wait_h(profile(ctx).game_hours);
        (wait_h >= 0.1).then_some(wait_h)
    }

    fn wait_for_pickup(&mut self, ctx: &mut GameContext) {
        let Some(wait_h) = self.pickup_wait_h(ctx) else {
            return;
        };
        let Some(ready_at) = self.job.ready_at_game_h else {
            return;
        };
        let facility = self.facility();
        let zone = ctx
            .world
            .city(&self.job.origin)
            .map(|c| ff_core::sim::timezones::city_zone(c))
            .unwrap_or(ff_core::sim::timezones::EASTERN);
        {
            let p = profile_mut(ctx);
            let start = p.game_hours;
            p.game_hours = ready_at;
            p.duty_log.record(
                "sleeper_berth",
                start,
                ready_at,
                &facility,
                "waiting for pickup opening",
            );
            p.hos.sleeper(wait_h * 60.0);
            p.fatigue = ff_core::sim::hos::rest_sleep(p.fatigue, wait_h * 60.0);
            p.repay_stimulant_loan(ready_at);
            let day = p.market_day();
            p.market.advance_to(day);
        }
        self.job.ready_at_game_h = None;
        self.save_state(ctx);
        self.refresh(ctx, false);
        ctx.audio.play("ui/notify");
        let clock = ff_core::sim::timezones::local_clock_text(profile(ctx).game_hours, zone, true);
        ctx.say(&format!(
            "Waited {} hours until pickup opening. It is {clock}. Ready to check in.",
            fmt_f(wait_h, 0)
        ));
    }

    pub fn check_in(&mut self, ctx: &mut GameContext) {
        if let Some(wait_h) = self.pickup_wait_h(ctx) {
            let zone = ctx
                .world
                .city(&self.job.origin)
                .map(|c| ff_core::sim::timezones::city_zone(c))
                .unwrap_or(ff_core::sim::timezones::EASTERN);
            let when =
                ff_core::sim::timezones::appointment_text(profile(ctx).game_hours, wait_h, zone);
            ctx.audio.play("ui/warning");
            ctx.say(&format!(
                "The freight is not ready until {when}, about {} hours from now. Choose Wait for \
                 pickup to rest until opening.",
                fmt_f(wait_h, 0)
            ));
            return;
        }
        let facility = self.facility();
        let (start, end) = {
            let p = profile_mut(ctx);
            let start = p.game_hours;
            p.game_hours += PICKUP_CHECK_IN_MIN / 60.0;
            let end = p.game_hours;
            p.duty_log.record(
                "on_duty_not_driving",
                start,
                end,
                &facility,
                "shipper check-in",
            );
            p.hos.on_duty(PICKUP_CHECK_IN_MIN);
            (start, end)
        };
        crate::states::city::city_on_duty_fatigue(ctx, start, end);
        self.charge_facility_idle(PICKUP_CHECK_IN_MIN);
        // A northbound trailer at a border transfer yard waits on its
        // paperwork before it is released: on duty, not driving.
        let plan = self.pickup_plan(ctx);
        let paperwork = if plan.paperwork_minutes > 0.0 {
            let line = paperwork_wait_line(&self.job, profile(ctx).game_hours);
            let p = profile_mut(ctx);
            let start = p.game_hours;
            p.game_hours += plan.paperwork_minutes / 60.0;
            let end = p.game_hours;
            p.duty_log.record(
                "on_duty_not_driving",
                start,
                end,
                &facility,
                "waiting on trailer paperwork",
            );
            p.hos.on_duty(plan.paperwork_minutes);
            crate::states::city::city_on_duty_fatigue(ctx, start, end);
            self.charge_facility_idle(plan.paperwork_minutes);
            line.map(|l| format!(" {l}")).unwrap_or_default()
        } else {
            String::new()
        };
        self.checked_in = true;
        self.save_state(ctx);
        self.refresh(ctx, false);
        ctx.audio.play("ui/notify");
        let doubles = self.doubles_clause();
        if plan.is_drop_hook() {
            ctx.say(&format!(
                "Checked in.{paperwork} Load on {} in the drop yard.{doubles}",
                plan.trailer
                    .as_ref()
                    .map(|t| t.spoken_name())
                    .unwrap_or_default()
            ));
        } else {
            ctx.say(&format!("Checked in.{paperwork} Dock assigned.{doubles}"));
        }
    }

    /// The hook-up and walk-around a set of doubles adds, with a leading
    /// space, or empty for a single trailer. Spoken at check-in and loading
    /// and shown on the pickup screen.
    fn doubles_clause(&self) -> String {
        let text = doubles_hook_text(self.job.cargo.key);
        if text.is_empty() {
            text
        } else {
            format!(" {text}")
        }
    }

    /// How this load gets on the truck: dropped and hooked, or live loaded.
    ///
    /// Derived from the job and the profile every time rather than stored, so
    /// it survives a save and a reload without a byte of new schema and always
    /// agrees with itself.
    pub fn pickup_plan(&self, ctx: &GameContext) -> PickupPlan {
        pickup_plan(&self.job, profile(ctx))
    }

    pub fn load(&mut self, ctx: &mut GameContext) {
        if self.loaded {
            return;
        }
        if !self.checked_in {
            ctx.say("Check in at the shipping office before loading.");
            return;
        }
        if self.truck.speed_mph() > DOCKING_MAX_MPH {
            ctx.audio.play("ui/error");
            ctx.say("Stop before loading.");
            return;
        }
        self.truck.throttle = 0.0;
        self.truck.brake = 1.0;
        self.truck.set_parking_brake();
        let plan = self.pickup_plan(ctx);
        let handling = FreightHandling::pickup(self.job.cargo, plan.is_drop_hook());
        let facility = self.facility();
        let (title, message, status) = if plan.is_drop_hook() {
            (
                "Hooking the loaded trailer",
                // The doubles time was said at check-in and stays on the
                // screen; the hook-up does not say it again.
                if ctx.settings.imperial() {
                    format!(
                        "Dropping your empty at {facility} and hooking {}, loaded with {} tons \
                         of {}.",
                        plan.trailer
                            .as_ref()
                            .map(|t| t.spoken_name())
                            .unwrap_or_default(),
                        fmt_f(self.job.weight_tons, 0),
                        self.job.spoken_cargo_label(),
                    )
                } else {
                    format!(
                        "Dropping your empty at {facility} and hooking {}, loaded with {} \
                         of {}.",
                        plan.trailer
                            .as_ref()
                            .map(|t| t.spoken_name())
                            .unwrap_or_default(),
                        ctx.settings.tons_text(self.job.weight_tons),
                        self.job.spoken_cargo_label(),
                    )
                },
                "Dropping and hooking.",
            )
        } else {
            (
                "Loading cargo",
                format!(
                    "Loading {} of {} at {facility}.",
                    ctx.settings.tons_text(self.job.weight_tons),
                    self.job.spoken_cargo_label(),
                ),
                "Loading cargo.",
            )
        };
        // The pickup screen is the active state while this runs, so that is
        // the handle the timer's completion reaches it through.
        let pickup = ctx
            .state()
            .expect("the pickup facility is the active state");
        ctx.push_state(TimedMessageState::freight_handling(
            title,
            &message,
            status,
            handling,
            move |ctx| {
                if let Ok(mut state) = pickup.try_borrow_mut() {
                    if let Some(pickup) = state.as_any_mut().downcast_mut::<PickupFacilityState>() {
                        pickup.finish_load(ctx);
                    }
                }
                ctx.pop_state();
            },
        ));
    }

    /// `_finish_load` minus its closing `pop_state`, which the timer's
    /// completion runs once this state is no longer borrowed.
    fn finish_load(&mut self, ctx: &mut GameContext) {
        let plan = self.pickup_plan(ctx);
        let facility = self.facility();
        let (start, end) = {
            let p = profile_mut(ctx);
            let start = p.game_hours;
            p.game_hours += plan.minutes / 60.0;
            let end = p.game_hours;
            let doubles = is_doubles_cargo(self.job.cargo.key);
            let activity = match (plan.is_drop_hook(), doubles) {
                (true, true) => "dropping and hooking a set of doubles",
                (true, false) => "dropping and hooking",
                (false, true) => "loading and hooking a set of doubles",
                (false, false) => "loading",
            };
            p.duty_log
                .record("on_duty_not_driving", start, end, &facility, activity);
            p.hos.on_duty(plan.minutes);
            (start, end)
        };
        crate::states::city::city_on_duty_fatigue(ctx, start, end);
        self.charge_facility_idle(plan.minutes);
        self.loaded = true;
        self.just_loaded = true;
        self.save_state(ctx);
        // first_pickup is retired as an award; this hook now awards the merged
        // "first_day" badge (first_dispatch + air_ready + first_pickup). The
        // three retired ids keep their catalog entries so the cloud
        // validator's allow-list never sees a removed id.
        ctx.award_achievement("first_day");
        if plan.is_drop_hook() {
            ctx.award_achievement("first_drop_hook");
        } else if plan.detention_minutes > 0.0 && is_owner_operator(&profile(ctx).business_status) {
            ctx.award_achievement("detention_paid");
        }
    }

    fn start_ferry_leg(&mut self, ctx: &mut GameContext, route: Route, lead: String) {
        start_loaded_drive_with_rain(
            ctx,
            self.job.clone(),
            route,
            LoadedDriveOptions {
                air_brake: Some(self.truck.air_brake_snapshot()),
                engine_on: self.truck.engine_on,
                speed_control_armed: self.speed_control_armed,
                speed_control_target_mph: self.speed_control_target_mph,
                trailer_refused: self.trailer_refused,
                lead,
                team: self.team_departure,
            },
            &mut self.dock_rain,
        );
    }

    pub fn depart_for_destination(&mut self, ctx: &mut GameContext) {
        if !self.loaded {
            ctx.say("Load the cargo before departing.");
            return;
        }
        // A load that rides the ferry drives to the departure terminal
        // first; the receiver waits in the booking until the crossing.
        if self.job.ferry_ahead() {
            if let Some(data) = ff_core::data::ferries::ferries() {
                self.job = self.job.to_port_leg(ctx.world, data);
            }
            let world = ctx.world;
            if world.resolve_city_key(&self.job.origin)
                == world.resolve_city_key(&self.job.destination)
            {
                // The shipper is in the port town: the street to the
                // terminal is the whole drive.
                if let Ok(route) = world.facility_approach_route_with(
                    &self.job.origin,
                    &self.job.origin_location,
                    false,
                ) {
                    let lead = crate::states::city::ferry::ferry_route_lead(ctx, &self.job)
                        .unwrap_or_default();
                    self.start_ferry_leg(ctx, route, lead);
                    return;
                }
            }
        }
        let load = self.job.crossing_load();
        let open = ctx
            .world
            .supported_route_options(&self.job.origin, &self.job.destination, 3)
            .unwrap_or_default();
        // A tunnel or bridge whose rules turn this load away is planned
        // around before the truck leaves; with no legal road the load stays.
        let refused_on_open = open.first().and_then(|best| {
            best.legs
                .iter()
                .flat_map(|leg| leg.crossings.iter())
                .find_map(|c| {
                    c.refusal_spoken(&load)
                        .map(|reason| (c.name.clone(), reason))
                })
        });
        let routes = if load.regulated() {
            ctx.world
                .legal_route_options(&self.job.origin, &self.job.destination, 3, &load)
                .unwrap_or_default()
        } else {
            open
        };
        if routes.is_empty() {
            ctx.audio.play("ui/error");
            match &refused_on_open {
                Some((_, reason)) => ctx.say(&format!(
                    "Dispatch cannot find a legal route for this load. {reason}"
                )),
                None => ctx.say("Dispatch cannot find a route for this load."),
            }
            return;
        }
        let crossing_note = refused_on_open.map(|(name, _)| format!("Routed around the {name}."));
        // STAA twin trailers: refuse ALCAN / Canada / Alaska by policy, then
        // keep only National Network / reasonable-access lanes. Dropping some
        // options is a reroute; dropping all refuses with the matching line.
        let (routes, staa_note) = if cargo_requires_national_network(self.job.cargo.key) {
            let origin_key = ctx.world.resolve_city_key(&self.job.origin);
            let dest_key = ctx.world.resolve_city_key(&self.job.destination);
            let city_blocked = |key: &str| {
                ctx.world
                    .cities
                    .get(key)
                    .map(city_outside_lower_48)
                    .unwrap_or_else(|| city_key_outside_lower_48(key))
            };
            if city_blocked(&origin_key)
                || city_blocked(&dest_key)
                || routes.iter().all(route_outside_lower_48)
            {
                ctx.audio.play("ui/error");
                ctx.say(STAA_DOUBLES_CORRIDOR_REFUSAL);
                return;
            }
            let before = routes.len();
            let filtered = filter_staa_doubles_routes(&routes);
            if filtered.is_empty() {
                ctx.audio.play("ui/error");
                ctx.say(STAA_DOUBLES_ROUTE_REFUSAL);
                return;
            }
            let note = if filtered.len() < before {
                Some(STAA_DOUBLES_REROUTE_NOTE)
            } else {
                None
            };
            (filtered, note)
        } else if cargo_requires_lcv_turnpike(self.job.cargo.key) {
            let before = routes.len();
            // The turnpike allowlist, and a recorded LCV cap in every state
            // the lane touches: a state without one makes the lane illegal
            // for this set at any weight, so it is dropped, never capped at
            // 80,000 lb.
            let filtered: Vec<_> = filter_lcv_turnpike_routes(&routes)
                .into_iter()
                .filter(|route| {
                    TrailerSet::for_cargo_on_route(self.job.cargo.key, ctx.world, Some(route))
                        .is_some()
                })
                .collect();
            if filtered.is_empty() {
                ctx.audio.play("ui/error");
                ctx.say(LCV_TURNPIKE_ROUTE_REFUSAL);
                return;
            }
            let note = if filtered.len() < before {
                Some(LCV_TURNPIKE_REROUTE_NOTE)
            } else {
                None
            };
            (filtered, note)
        } else {
            (routes, None)
        };
        let mut seasonal_routes_removed = false;
        let routes = if self.job.bobtail {
            routes
        } else {
            let before = routes.len();
            let hours = dispatch_calendar_hours(ctx);
            let filtered: Vec<Route> = routes
                .iter()
                .filter(|route| {
                    let Some(restriction) = strictest_on_route(route, hours) else {
                        return true;
                    };
                    let mut truck = self.truck.clone();
                    truck.trailer_set = TrailerSet::legacy_trip_on_route(
                        self.job.cargo.key,
                        ctx.world,
                        Some(route),
                    );
                    truck.cargo_kg = self.job.weight_tons * KG_PER_TON;
                    truck.gross_mass_kg() <= seasonal_gvw_cap_kg(&truck, restriction.percent)
                })
                .cloned()
                .collect();
            if filtered.is_empty() {
                routes
            } else {
                seasonal_routes_removed = filtered.len() < before;
                filtered
            }
        };
        let mut reroute_note = staa_note.map(str::to_string);
        if let Some(crossing) = crossing_note {
            match &mut reroute_note {
                Some(note) => {
                    note.push(' ');
                    note.push_str(&crossing);
                }
                None => reroute_note = Some(crossing),
            }
        }
        if seasonal_routes_removed {
            match &mut reroute_note {
                Some(note) => {
                    note.push(' ');
                    note.push_str(SEASONAL_WEIGHT_REROUTE_NOTE);
                }
                None => reroute_note = Some(SEASONAL_WEIGHT_REROUTE_NOTE.to_string()),
            }
        }
        // The world ranks the options by distance; dispatch re-ranks them by
        // the construction the state 511 feeds report on each, the way a
        // dispatcher checks 511 before naming the lane.
        let routing = dispatch_routing(ctx, &routes);
        if dispatch_policy(profile(ctx)).assigns_route {
            // Company drivers run the lane dispatch gives them. Route choice
            // is an owner-operator freedom.
            let construction = dispatch_route_line(&routes, &routing, ctx.world, &ctx.settings);
            let route = routes[routing.pick()].clone();
            // The board posted the first lane; construction or weather can
            // send the truck a longer one, and the carrier pays the miles
            // it sends.
            let rerated = routing.pick() != 0 && {
                let extra_drive_h = route_drive_hours(Some(&route), 0.0, Some(ctx.world))
                    - route_drive_hours(routes.first(), 0.0, Some(ctx.world));
                self.job
                    .rerate_for_dispatched_miles(route.miles(), extra_drive_h)
            };
            let mut lead = String::new();
            if let Some(note) = reroute_note.as_deref() {
                lead.push_str(note);
                lead.push(' ');
            }
            if !construction.is_empty() {
                lead.push_str(&construction);
                lead.push(' ');
            }
            // The city only: the At the wheel line right after names the
            // facility (owner, 2026-11-04: only the essentials).
            match crate::states::city::ferry::ferry_route_lead(ctx, &self.job) {
                Some(line) => lead.push_str(&line),
                None => lead.push_str(&format!(
                    "Dispatch routed you to {}. ",
                    self.job.spoken_destination()
                )),
            }
            if rerated {
                lead.push_str(&format!(
                    "The load now pays for {}, {} dollars. ",
                    ctx.settings.distance_text(self.job.credited_mi(), false),
                    fmt_grouped(self.job.pay, 0)
                ));
            }
            start_loaded_drive_with_rain(
                ctx,
                self.job.clone(),
                route,
                LoadedDriveOptions {
                    air_brake: Some(self.truck.air_brake_snapshot()),
                    engine_on: self.truck.engine_on,
                    speed_control_armed: self.speed_control_armed,
                    speed_control_target_mph: self.speed_control_target_mph,
                    trailer_refused: self.trailer_refused,
                    lead,
                    team: self.team_departure,
                },
                &mut self.dock_rain,
            );
            return;
        }
        // Dispatch's pick reads as route 1; each option says what 511 has on it.
        let mut dispatch_note = route_planning_note(&routes, &routing, ctx.world);
        // A load a tunnel or bridge turns away was planned around it: the
        // note leads the route choice.
        if let Some(note) = reroute_note.as_deref() {
            dispatch_note = format!("{note} {dispatch_note}").trim_end().to_string();
        }
        // The routes run to the departure terminal; the crossing is named.
        if let Some(line) = crate::states::city::ferry::ferry_route_lead(ctx, &self.job) {
            dispatch_note = format!("{line}{dispatch_note}").trim_end().to_string();
        }
        let notes: Vec<String> = routing
            .order
            .iter()
            .map(|&i| {
                let mut note = routing
                    .report(i)
                    .map(|report| route_option_note(report, &ctx.settings))
                    .unwrap_or_default();
                let weather = routing
                    .weather_report(i)
                    .map(route_option_weather_note)
                    .unwrap_or_default();
                if !weather.is_empty() {
                    if !note.is_empty() {
                        note.push(' ');
                    }
                    note.push_str(&weather);
                }
                note
            })
            .collect();
        let routes: Vec<Route> = routing.order.iter().map(|&i| routes[i].clone()).collect();
        let select = RouteSelectState::new(
            ctx,
            self.job.clone(),
            routes,
            RouteSelectOptions {
                back_label: "Back to pickup facility".to_string(),
                air_brake: Some(self.truck.air_brake_snapshot()),
                engine_on: self.truck.engine_on,
                speed_control_armed: self.speed_control_armed,
                speed_control_target_mph: self.speed_control_target_mph,
                trailer_refused: self.trailer_refused,
                notes,
                dispatch_note,
                team: self.team_departure,
            },
        );
        DockRain::stop(&mut self.dock_rain, ctx);
        ctx.push_state(select);
    }

    /// `_status`: the pickup status line.
    pub fn status(&mut self, ctx: &mut GameContext) {
        let state = if self.loaded && self.job.cargo.key == LIVESTOCK_CARGO_KEY {
            "loaded"
        } else if self.loaded {
            "loaded and sealed"
        } else if self.checked_in {
            "checked in, waiting to load"
        } else {
            "not checked in"
        };
        let brake = if self.truck.parking_brake {
            "parking brake set"
        } else {
            "parking brake released"
        };
        let engine = if self.truck.engine_on {
            "Engine running"
        } else {
            "Engine off"
        };
        let text = if ctx.settings.imperial() {
            format!(
                "Pickup {}: {state}. {} tons of {} for {}. {}. {engine}. Air {} psi, \
                 {brake}.{}",
                self.facility(),
                fmt_f(self.job.weight_tons, 0),
                self.job.spoken_cargo_label(),
                self.job.destination_facility_text(),
                ctx.settings.speed_text(self.truck.speed_mph()),
                fmt_f(self.truck.air_pressure_psi(), 0),
                self.speed_control_pause_text(ctx)
            )
        } else {
            format!(
                "Pickup {}: {state}. {} of {} for {}. {}. {engine}. Air {} psi, \
                 {brake}.{}",
                self.facility(),
                ctx.settings.tons_text(self.job.weight_tons),
                self.job.spoken_cargo_label(),
                self.job.destination_facility_text(),
                ctx.settings.speed_text(self.truck.speed_mph()),
                fmt_f(self.truck.air_pressure_psi(), 0),
                self.speed_control_pause_text(ctx)
            )
        };
        // The idling bill lives here rather than on the loaded line, where
        // it was trivia spoken over the next instruction (owner, 2026-11-04).
        // Rounded to a tenth, so the smallest number spoken is one worth
        // hearing rather than "0.0 gallons".
        let idle = if round_py_n(self.idle_gallons, 1) > 0.0 {
            if ctx.settings.imperial() {
                format!(
                    " Idling here burned {} gallons.",
                    fmt_f(self.idle_gallons, 1)
                )
            } else {
                format!(
                    " Idling here burned {} liters.",
                    fmt_f(self.idle_gallons / ctx.settings.per_volume(1.0), 1)
                )
            }
        } else {
            String::new()
        };
        ctx.say(&format!("{text}{idle}"));
    }

    fn save_and_quit(&mut self, ctx: &mut GameContext) {
        self.save_state(ctx);
        ctx.say("Saved. The pickup resumes here.");
        MainMenuState::arm_update_check(&ctx.settings);
        DockRain::stop(&mut self.dock_rain, ctx);
        ctx.reset_to(MainMenuState::new());
    }

    fn cancel(&mut self, ctx: &mut GameContext) {
        let at_shipper = ctx.world.resolve_city_key(&self.job.origin)
            == ctx.world.resolve_city_key(&profile(ctx).current_city);
        {
            let p = profile_mut(ctx);
            p.active_trip = None;
            p.dispatch_board_cache = None;
            // The truck is at the shipper it was picking up from.
            if at_shipper && !self.job.bobtail {
                p.parked_facility = self.job.origin_location.clone();
            }
            // Every other way a run ends frees the advance for the next load.
            p.pay_advance_used_for_load = false;
        }
        ctx.save_profile();
        let parked = crate::states::city::parked_at(ctx);
        ctx.say(&format!(
            "Pickup canceled. Parked {}.",
            parked.phrase(ctx.world)
        ));
        let city = CityMenuState::new(ctx, false);
        DockRain::stop(&mut self.dock_rain, ctx);
        ctx.reset_to(city);
    }
}

impl FacilityEngine for PickupFacilityState {
    fn facility_engine_on(&self, _ctx: &GameContext) -> bool {
        self.truck.engine_on
    }

    fn with_facility_truck<R>(
        &mut self,
        ctx: &mut GameContext,
        f: impl FnOnce(&mut GameContext, &mut TruckState) -> R,
    ) -> R {
        f(ctx, &mut self.truck)
    }

    fn facility_engine_item(&self, _ctx: &GameContext) -> MenuItem<Self> {
        if self.truck.engine_on {
            return MenuItem::new(FACILITY_ENGINE_SHUT_DOWN_ITEM, |s: &mut Self, ctx| {
                s.toggle_facility_engine(ctx)
            })
            .help("No fuel burned and no idle noise while parked.");
        }
        MenuItem::new(FACILITY_ENGINE_START_ITEM, |s: &mut Self, ctx| {
            s.toggle_facility_engine(ctx)
        })
        .help("Starts the engine. The parking brake needs 100 psi of air.")
    }

    fn on_facility_engine_changed(&mut self, ctx: &mut GameContext) {
        // The snapshot already carries engine_on, so a shutdown here resumes
        // shut down rather than the truck quietly restarting itself on load.
        self.save_state(ctx);
    }
}

impl Menu for PickupFacilityState {
    /// A prompt to answer: Escape answers it, so touch adds no Back row.
    fn touch_back_row(&self) -> bool {
        false
    }

    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn presence(&self, _ctx: &GameContext) -> Option<PresenceState> {
        let activity = if self.loaded {
            "Loaded and ready to roll"
        } else if self.checked_in {
            "Loading at the dock"
        } else {
            "At a pickup facility"
        };
        Some(PresenceState::new(
            activity,
            &format!(
                "{} for {}",
                self.job.spoken_cargo_label(),
                self.job.spoken_destination()
            ),
        ))
    }

    /// The dock is part of the job: the driver stays on the drivers list
    /// between the deadhead and the loaded leg, with the dock's own line.
    fn online_presence(&self, ctx: &GameContext) -> Option<crate::online_presence::OnlineReport> {
        self.presence(ctx)
            .map(crate::online_presence::OnlineReport::hauling)
    }

    fn enter(&mut self, ctx: &mut GameContext) {
        let sequence =
            select_menu_music_sequence(ctx.profile.as_ref().map(|p| p as &dyn MenuMusicProfile));
        let refs: Vec<&str> = sequence.iter().map(String::as_str).collect();
        ctx.play_music_sequence("menu", &refs);
        sync_facility_engine_audio(ctx, &self.truck);
        base_menu_enter(self, ctx);
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        self.ambience = Some(ctx.claim_ambient(facility_ambient_key(&self.job.origin_type)));
        let precipitation = self
            .dock_precipitation
            .or_else(|| DockPrecipitation::cached_at(ctx, &self.job.origin));
        self.dock_precipitation = precipitation;
        self.dock_rain = DockRain::enter(ctx, precipitation, &self.job.origin_type);
        // Loading takes a while; by departure the live answers are usually in.
        warm_route_feeds(ctx, &self.job.origin, &self.job.destination);
        let plan = self.pickup_plan(ctx);
        let facility = self.facility();
        let lead = if self.loaded {
            let destination = self.job.spoken_destination();
            let mut lead = self
                .cattle_loaded_line(ctx.settings.imperial())
                .unwrap_or_else(|| format!("Loaded and sealed for {destination}."));
            if self.just_loaded {
                let minutes = fmt_f(plan.minutes, 0);
                lead = if plan.is_drop_hook() {
                    format!("Hooked for {destination} in {minutes} minutes.")
                } else {
                    format!("Loaded for {destination} in {minutes} minutes.")
                };
                // A company driver's detention goes to the carrier, so only
                // an owner-operator hears what it pays.
                if plan.detention_minutes > 0.0 && is_owner_operator(&profile(ctx).business_status)
                {
                    let dollars = fmt_grouped(plan.detention_pay(), 0);
                    lead.push_str(&format!(" Detention pay {dollars} dollars at settlement."));
                }
                // The trailer was named at check-in; a sound one is not
                // news, so only its condition when it is worn or defective.
                if let Some(trailer) = plan.trailer.as_ref() {
                    let condition = trailer.condition_text();
                    let defect = trailer.defect();
                    if condition != "in good shape" || defect.is_some() {
                        lead.push_str(&format!(" The trailer is {condition}."));
                    }
                    if let Some(defect) = defect {
                        lead.push_str(&format!(" Walking around it you find a {defect}."));
                    }
                }
                self.just_loaded = false;
            }
            lead
        } else if self.checked_in {
            if plan.is_drop_hook() {
                format!(
                    "Checked in at {facility}. Load on {} in the drop yard.",
                    plan.trailer
                        .as_ref()
                        .map(|t| t.spoken_name())
                        .unwrap_or_default()
                )
            } else {
                format!("Checked in at {facility}. Dock assigned.")
            }
        } else if self.pulled_in {
            // "Pulling into X." was the line just before (owner, 2026-11-04).
            String::new()
        } else {
            format!("Arrived at {facility}.")
        };
        let speed_control = if self.announce_speed_control_status {
            self.speed_control_pause_text(ctx)
        } else {
            String::new()
        };
        self.announce_speed_control_status = false;
        self.pulled_in = false;
        let intro = self
            .team_intro(ctx)
            .map(|intro| format!(" {intro}"))
            .unwrap_or_default();
        let current = self.current_text(ctx);
        let text = format!("{lead}{speed_control}{intro} {current}");
        ctx.say(text.trim_start());
    }

    fn on_app_return(&mut self, ctx: &mut GameContext) {
        if let Some(rain) = &self.dock_rain {
            rain.play(ctx);
        }
        self.speak_current(ctx);
    }

    fn exit(&mut self, ctx: &mut GameContext) {
        DockRain::stop(&mut self.dock_rain, ctx);
        if let Some(claim) = self.ambience.take() {
            ctx.release_ambient(claim);
        }
        // Save and quit, or cancel: the idle must not follow the driver to
        // the title or the terminal. A departing drive brings its own back.
        ctx.audio.engine_stop_with(false);
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let plan = self.pickup_plan(ctx);
        let wait_item = self.pickup_wait_h(ctx).map(|wait_h| {
            let zone = ctx
                .world
                .city(&self.job.origin)
                .map(|c| ff_core::sim::timezones::city_zone(c))
                .unwrap_or(ff_core::sim::timezones::EASTERN);
            let when =
                ff_core::sim::timezones::appointment_text(profile(ctx).game_hours, wait_h, zone);
            MenuItem::new(
                format!("Wait for pickup at {when} ({} hours)", fmt_f(wait_h, 0)),
                |s: &mut Self, ctx| s.wait_for_pickup(ctx),
            )
            .help("Rests in the berth until the shipping office opens.")
        });
        let primary = if self.loaded {
            MenuItem::new("Depart for destination", |s: &mut Self, ctx| {
                s.team_departure = None;
                s.depart_for_destination(ctx)
            })
            .help("Starts the loaded run.")
        } else if self.checked_in && plan.is_drop_hook() {
            MenuItem::new("Drop and hook in the yard", |s: &mut Self, ctx| s.load(ctx)).help(
                "Hooks the trailer the shipper already loaded. Quicker than a dock, but the \
                 trailer is whatever the yard has.",
            )
        } else if self.checked_in {
            let dock_help = if is_owner_operator(&profile(ctx).business_status) {
                "Past two hours at the dock earns detention pay on this settlement."
            } else {
                "Past two hours at the dock is billed as detention on the carrier settlement, \
                 not to you."
            };
            MenuItem::new("Load cargo at dock", |s: &mut Self, ctx| s.load(ctx)).help(dock_help)
        } else {
            MenuItem::new("Check in at shipping office", |s: &mut Self, ctx| {
                s.check_in(ctx)
            })
            .help("Gets the dock assignment.")
        };
        let mut items = Vec::new();
        if let Some(wait) = wait_item {
            items.push(wait);
        }
        items.push(primary);
        // Escape here reads the status instead of leaving, and the row
        // focus opens on is where F1 finds that out; the menu's intro is
        // heard only when it has no rows (director, 2026-12-11). A touch
        // screen keeps the plain help: it has no Escape.
        if let Some(first) = items.first_mut() {
            if let crate::states::base::Label::Text(plain) = &first.help {
                let plain = plain.clone();
                first.help =
                    crate::states::base::Label::Text(format!("{plain} {PICKUP_ESCAPE_HELP}"));
                first.touch_help = Some(crate::states::base::Label::Text(plain));
            }
        }
        items.extend(self.evening_load_row(ctx));
        items.extend(self.team_departure_rows(ctx));
        if self.loaded && plan.trailer.is_some() {
            items.push(
                MenuItem::new("Walk around the trailer", |s: &mut Self, ctx| {
                    s.walk_around(ctx)
                })
                .help(
                    "Lamps, brake adjustment, and tires. Anything wrong is yours once you pull \
                     out of the gate.",
                ),
            );
        }
        if self.offer_refusal && !self.trailer_refused {
            items.push(
                MenuItem::new("Refuse this trailer", |s: &mut Self, ctx| {
                    s.refuse_trailer(ctx)
                })
                .help(format!(
                    "The yard brings a sound one. About {} minutes, and the yard keeps the \
                     problem.",
                    fmt_f(TRAILER_SWAP_MIN, 0)
                )),
            );
        }
        items.push(self.facility_engine_item(ctx));
        items.push(
            MenuItem::new("Pickup status", |s: &mut Self, ctx| s.status(ctx))
                .help("Facility, cargo, destination, and next step."),
        );
        items.push(
            MenuItem::new("Save and quit to main menu", |s: &mut Self, ctx| {
                s.save_and_quit(ctx)
            })
            .help("Saves the pickup to resume here."),
        );
        items.push(
            MenuItem::new(
                "Cancel pickup and return to terminal",
                |s: &mut Self, ctx| s.cancel(ctx),
            )
            .help("Gives up this job and returns to the terminal."),
        );
        items
    }

    fn go_back(&mut self, ctx: &mut GameContext) {
        self.status(ctx);
    }

    fn lines(&self, ctx: &GameContext) -> Vec<String> {
        let state = if self.loaded {
            "Loaded and sealed"
        } else if self.checked_in {
            "Checked in"
        } else {
            "Check-in required"
        };
        let mut lines = vec![
            self.menu.title.clone(),
            format!("Facility: {}", self.facility()),
            format!(
                "Cargo: {} of {}",
                ctx.settings.tons_text(self.job.weight_tons),
                self.job.spoken_cargo_label()
            ),
            format!("Destination: {}", self.job.spoken_destination()),
            format!("Status: {state}"),
        ];
        if is_doubles_cargo(self.job.cargo.key) {
            lines.push(format!(
                "Doubles: two hook-ups and a walk-around of both trailers and the dolly, {} \
                 extra minutes of work",
                fmt_f(doubles_hook_extra_min(self.job.cargo.key), 0)
            ));
        }
        lines.extend([
            format!(
                "Speed: {}",
                ctx.settings.hud_speed_text(self.truck.speed_mph())
            ),
            format!(
                "Engine: {}",
                if self.truck.engine_on {
                    "running"
                } else {
                    "off"
                }
            ),
            format!(
                "Air: {} psi   \
                 {}",
                fmt_f(self.truck.air_pressure_psi(), 0),
                if self.truck.parking_brake {
                    "parking set"
                } else {
                    "parking released"
                }
            ),
        ]);
        if self.speed_control_armed {
            let target = match self.speed_control_target_mph {
                Some(mph) => ctx.settings.speed_text(mph),
                None => "posted limit when the open road begins".to_string(),
            };
            lines.push(format!("Cruise: paused   Cruise speed: {target}"));
        }
        lines.push(String::new());
        for (i, item) in self.menu.items.iter().enumerate() {
            let marker = if i == self.menu.index { "> " } else { "  " };
            lines.push(format!("{marker}{}", item.text(self, ctx)));
        }
        lines
    }
}

impl_state_for_menu!(PickupFacilityState);

// -- RouteSelectState ---------------------------------------------------------------------

/// The keyword arguments of `RouteSelectState.__init__`.
#[derive(Debug, Clone)]
pub struct RouteSelectOptions {
    pub back_label: String,
    pub air_brake: Option<Value>,
    pub engine_on: bool,
    pub speed_control_armed: bool,
    pub speed_control_target_mph: Option<f64>,
    pub trailer_refused: bool,
    /// One per route, in the routes' order: the 511 construction on that
    /// option in dispatch's words, or empty.
    pub notes: Vec<String>,
    /// Why dispatch put the first route first, when construction decided it.
    pub dispatch_note: String,
    /// The co-driver takes the wheel from the dock.
    pub team: Option<TeamMode>,
}

impl Default for RouteSelectOptions {
    fn default() -> Self {
        RouteSelectOptions {
            back_label: "Back to dispatch board".to_string(),
            air_brake: None,
            engine_on: false,
            speed_control_armed: false,
            speed_control_target_mph: None,
            trailer_refused: false,
            notes: Vec::new(),
            dispatch_note: String::new(),
            team: None,
        }
    }
}

pub struct RouteSelectState {
    menu: MenuCore<Self>,
    pub job: Job,
    pub routes: Vec<Route>,
    opts: RouteSelectOptions,
}

impl RouteSelectState {
    pub fn new(
        ctx: &mut GameContext,
        job: Job,
        routes: Vec<Route>,
        opts: RouteSelectOptions,
    ) -> Self {
        let world = ctx.world;
        if let Some(provider) = ctx.real_weather_provider() {
            for route in &routes {
                for name in &route.cities {
                    // The city's country picks the live service.
                    let Some(city) = world.cities.get(name) else {
                        continue;
                    };
                    if let Some(service) = WeatherService::for_country(&city.country) {
                        provider.request_from(service, &city.key, city.lat, city.lon);
                    }
                }
            }
        }
        RouteSelectState {
            menu: MenuCore::new("Route planning").with_intro_help("Enter starts the drive."),
            job,
            routes,
            opts,
        }
    }

    /// The cities a route passes through, state-qualified so an unknown
    /// town still points the compass ("McCall, Idaho": ah, we head north).
    /// Long chains are capped for speech; F1 help reads the full list.
    fn via_text(ctx: &GameContext, route: &Route) -> String {
        let vias = Self::vias(ctx, route);
        if vias.is_empty() {
            return "passing no major cities".to_string();
        }
        if vias.len() > 3 {
            return format!(
                "through {}, and {} more",
                vias[..3].join(", "),
                vias.len() - 3
            );
        }
        format!("through {}", vias.join(", "))
    }

    fn vias(ctx: &GameContext, route: &Route) -> Vec<String> {
        let n = route.cities.len();
        if n < 2 {
            return Vec::new();
        }
        route.cities[1..n - 1]
            .iter()
            .map(|name| ctx.world.spoken_city(name, Some(true)))
            .collect()
    }

    fn speak_forecast(&mut self, ctx: &mut GameContext, route_index: usize) {
        let world = ctx.world;
        let live_calendar = ctx.settings.live_weather_controls_calendar;
        let calendar_hours = profile(ctx).calendar_game_hours();
        let cities: Vec<String> = self.routes[route_index]
            .cities
            .iter()
            .skip(1)
            .take(5)
            .cloned()
            .collect();
        let live: Option<Vec<String>> = ctx.real_weather_provider().map(|provider| {
            let mut parts = Vec::new();
            for name in &cities {
                let Some(city) = world.cities.get(name) else {
                    continue;
                };
                let kind = provider.get(&city.key);
                let spoken_city = world.spoken_city(name, Some(true));
                let Some(kind) = kind else {
                    let status = if provider.unavailable(&city.key) {
                        "no live weather"
                    } else {
                        "live weather still loading"
                    };
                    parts.push(format!("{spoken_city}: {status}"));
                    continue;
                };
                let hours = if live_calendar {
                    real_clock_game_hours(None)
                } else {
                    calendar_hours
                };
                let observed = if live_calendar {
                    provider.get_temperature(&city.key)
                } else {
                    None
                };
                // The career clock is Eastern; the curve reads the city's own.
                let temperature_hours = if live_calendar {
                    hours
                } else {
                    ff_core::sim::timezones::to_local(
                        hours,
                        ff_core::sim::timezones::city_zone(city),
                    )
                };
                let kind = adjust_for_calendar(
                    kind,
                    Some(
                        observed
                            .unwrap_or_else(|| temperature_c(city.climate(), temperature_hours)),
                    ),
                    Some(hours),
                );
                parts.push(format!("{spoken_city}: {}", kind.value()));
            }
            parts
        });
        if let Some(parts) = live {
            ctx.say(&format!("Weather along the route. {}.", parts.join(". ")));
            return;
        }
        // One stretch per state, province or territory in route order, its
        // weather drawn from the first route city in it; leg miles count
        // toward the state the leg starts in.
        let route = &self.routes[route_index];
        let mut stretches: Vec<StateStretch> = Vec::new();
        for (i, city_name) in route.cities.iter().enumerate() {
            let Some(city) = world.cities.get(city_name) else {
                continue;
            };
            let miles = route.legs.get(i).map_or(0.0, |leg| leg.miles);
            match stretches.last_mut() {
                Some(last) if last.name == city.state => last.miles += miles,
                _ => {
                    let ws = WeatherSystem::new(&city.region, None, None, None, true);
                    stretches.push(StateStretch {
                        name: city.state.clone(),
                        miles,
                        weather: ws.current.value().to_string(),
                    });
                }
            }
        }
        ctx.say(&forecast_line(&stretches));
    }

    fn start(&mut self, ctx: &mut GameContext, route_index: usize) {
        let route = self.routes[route_index].clone();
        start_loaded_drive(
            ctx,
            self.job.clone(),
            route,
            LoadedDriveOptions {
                air_brake: self.opts.air_brake.clone(),
                engine_on: self.opts.engine_on,
                speed_control_armed: self.opts.speed_control_armed,
                speed_control_target_mph: self.opts.speed_control_target_mph,
                trailer_refused: self.opts.trailer_refused,
                // The route screen just named the destination.
                lead: String::new(),
                team: self.opts.team,
            },
        );
    }
}

impl Menu for RouteSelectState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        let current = self.current_text(ctx);
        let dispatch_note = if self.opts.dispatch_note.is_empty() {
            String::new()
        } else {
            format!("{} ", self.opts.dispatch_note)
        };
        ctx.say(&format!(
            "Route planning to {}. \
             {} route option{}. {dispatch_note}{current}",
            self.job.spoken_destination(),
            self.routes.len(),
            if self.routes.len() != 1 { "s" } else { "" }
        ));
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> = Vec::new();
        let clock = ctx
            .profile
            .as_ref()
            .filter(|_| limits(&ctx.settings.hos_mode).is_some())
            .map(|p| p.hos.clone());
        for (i, route) in self.routes.iter().enumerate() {
            let note = self
                .opts
                .notes
                .get(i)
                .filter(|note| !note.is_empty())
                .map(|note| format!(" {note}"))
                .unwrap_or_default();
            let label = format!(
                "Route {}: \
                 {}, \
                 {}. \
                 {}{note}",
                i + 1,
                route.describe(&ctx.settings.distance_text(route.miles(), false)),
                Self::via_text(ctx, route),
                route_planning_summary(route, clock.as_ref(), self.job.team)
            );
            let mut vias = Self::vias(ctx, route);
            if vias.is_empty() {
                vias.push("no major cities".to_string());
            }
            items.push(
                MenuItem::new(label, move |s: &mut Self, ctx| s.start(ctx, i))
                    .help(format!("Via {}. W for weather.", vias.join(", ")))
                    .touch_help(
                        match ctx
                            .bindings
                            .menu_moved(MenuCommand::ScreenSummary, TouchForm::Opening)
                        {
                            None => format!(
                                "Via {}. Tap with three fingers for weather.",
                                vias.join(", ")
                            ),
                            Some(words) if words.is_empty() => format!("Via {}.", vias.join(", ")),
                            Some(words) => format!("Via {}. {words} for weather.", vias.join(", ")),
                        },
                    ),
            );
        }
        let back_label = self.opts.back_label.clone();
        items.push(MenuItem::new(back_label, |s: &mut Self, ctx| {
            s.go_back(ctx)
        }));
        items
    }

    fn handle_event(&mut self, ctx: &mut GameContext, event: &InputEvent) {
        if let Some((key, _, _)) = event.key_down() {
            // Tab as well, so a three-finger tap reaches the forecast.
            if matches!(key, Key::W | Key::Tab) && self.menu.index < self.routes.len() {
                let index = self.menu.index;
                self.speak_forecast(ctx, index);
                return;
            }
        }
        default_handle_event(self, ctx, event);
    }
}

impl_state_for_menu!(RouteSelectState);
