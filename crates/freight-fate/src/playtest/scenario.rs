//! One request that puts the sandbox career in any situation an agent wants
//! to drive: any city, any level, any business status, cash, reputation,
//! credentials, local clock, fuel, damage, rest, market and board seeds,
//! any setting, with or without a load in progress. The agent server's
//! `scenario` tool; nothing here is reachable from the shipped menus.
//!
//! Every field is optional and applied in place on the career the process
//! runs -- for the agent server that is always the audited sandbox copy, so
//! a scenario can be as unreasonable as the test needs. The terminal screen
//! is rebuilt afterwards so the dispatch board, the garage and the clock
//! all read the new situation.

use serde_json::{Map, Value};

use ff_core::data::world::World;
use ff_core::models::business_stage::BusinessStage;
use ff_core::models::career::LEVEL_XP;
use ff_core::models::career_ladder::MAX_CAREER_LEVEL;
use ff_core::models::carrier_home_time::{CarrierHomeTime, HomeTimeEvent};
use ff_core::models::credentials::credential_keys;
use ff_core::models::profile::Profile;
use ff_core::models::trucks::truck_model;
use ff_core::playtest_levers::{apply_city, apply_clock, resolve_city_forgiving};
use ff_core::pyfmt::fmt_grouped;
use ff_core::sim::alertness::Alertness;
use ff_core::sim::hos::HosClock;
use ff_core::sim::road_texture::song::HeldSong;
use ff_core::sim::vehicle::TruckState;
use ff_core::sim::weather::WeatherKind;

use crate::app::GameContext;

/// The co-driver's logbook counters, in game minutes. `None` leaves that
/// counter as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CoDriverHos {
    pub driving_min: Option<f64>,
    pub duty_min: Option<f64>,
    pub since_break_min: Option<f64>,
    /// Unbroken rest so far, in the sleeper, toward their 10 hours.
    pub rest_min: Option<f64>,
}

impl CoDriverHos {
    /// True when no counter was asked for.
    pub fn is_empty(&self) -> bool {
        *self == CoDriverHos::default()
    }

    /// Put the counters on the co-driver's logbook.
    pub fn apply(&self, hos: &mut HosClock) {
        if let Some(minutes) = self.driving_min {
            hos.driving_min = minutes;
        }
        if let Some(minutes) = self.duty_min {
            hos.duty_min = minutes;
        }
        if let Some(minutes) = self.since_break_min {
            hos.since_break_min = minutes;
        }
        if let Some(minutes) = self.rest_min {
            hos.off_duty_min = minutes;
            hos.non_driving_min = minutes;
            hos.status = "sleeper_berth".to_string();
        }
    }

    /// What the counters are now, for the agent to hear back.
    fn note(&self, hos: &HosClock) -> String {
        let left = ff_core::models::co_driver::shift_left_min(hos, "realistic").unwrap_or(0.0);
        format!(
            "Co-driver's logbook: {:.0} minutes driven, {:.0} on duty, {:.0} since a break, \
             {:.0} of rest; {left:.0} minutes of driving left on Realistic hours.",
            hos.driving_min, hos.duty_min, hos.since_break_min, hos.off_duty_min
        )
    }
}

/// The situation asked for. `None` leaves that part of the career alone.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scenario {
    /// The career's name when one has to be created (default "Playtest").
    pub name: Option<String>,
    pub city: Option<String>,
    pub level: Option<i64>,
    /// Exact career experience; wins over `level`.
    pub xp: Option<f64>,
    /// Whether the one-time line for experience past level 30 has been
    /// heard. Staging a level or experience marks it heard unless this is
    /// passed false, so a staged level 35 career is not greeted with it.
    pub banked_levels_heard: Option<bool>,
    pub deliveries: Option<i64>,
    /// Lifetime miles on the career record (the mile achievements read it).
    pub total_miles: Option<f64>,
    pub money: Option<f64>,
    pub reputation: Option<f64>,
    /// Where the career stands on the ownership ladder: `business_stage`
    /// by its key, or the older `business` (company, leased, independent).
    pub business: Option<BusinessStage>,
    /// Tractors the career owns, replacing what it held; the first is the
    /// one driven. Wear and fuel are fresh. `buy_in_paid` is left alone.
    pub owned_trucks: Option<Vec<String>>,
    /// Trailer program keys the career runs, replacing what it held.
    pub trailer_programs: Option<Vec<String>>,
    /// A `carriers.json` key the career drives for (or, as an
    /// owner-operator, is leased to). The truck stays where it is.
    pub carrier: Option<String>,
    /// The driver's home city; `Some("")` blanks it, as on a 1.9 save.
    pub home_city: Option<String>,
    pub carrier_home_time: Option<CarrierHomeTime>,
    /// The city a 1.9 save records the first delivery loading in;
    /// `Some("")` clears the record.
    pub first_delivery_city: Option<String>,
    /// Run the 1.9 copy's carry-over (home fix and state) on the career as
    /// staged, after the three fields above.
    pub copied_from_1_9: bool,
    /// The carry-over state, set directly, last.
    pub carryover: Option<ff_core::models::carryover::Carryover>,
    /// An independent's Canadian (or US) authority: not_held, held, or
    /// pending with `border_authority_ready_in_h` hours left. A scenario
    /// that puts the career at own authority without it stages not_held.
    pub border_authority: Option<ff_core::models::border_authority::BorderAuthority>,
    /// Credential keys bought outright, replacing what the career held.
    pub endorsements: Option<Vec<String>>,
    /// Local clock, 0 to 24, moved forward to.
    pub hour: Option<f64>,
    pub fuel_pct: Option<f64>,
    pub damage_pct: Option<f64>,
    /// Component wear on the active truck, 0 to 100: what a roadside
    /// inspection reads.
    pub tire_wear_pct: Option<f64>,
    pub brake_wear_pct: Option<f64>,
    /// A set of snow chains aboard (true) or none (false), how worn the set
    /// is, 0 to 100, and its spare repair links.
    pub chains: Option<bool>,
    pub chain_wear_pct: Option<f64>,
    pub chain_repair_links: Option<i64>,
    /// The driving record's lifetime citation count and the career's
    /// out-of-service events: together with damage they set the safety
    /// record band that decides who gets pulled into the inspection lane.
    pub citations: Option<i64>,
    pub out_of_service_events: Option<i64>,
    /// Hours the CDL stays suspended from now; 0 clears a suspension.
    pub cdl_suspended_h: Option<f64>,
    /// Why: suspended (the serious-violation ladder), disqualified (a major
    /// offense) or lifetime (a second one, no date); clear lifts all three.
    pub cdl_status: Option<String>,
    /// A full sleep taken: hours of service and fatigue reset.
    pub rested: bool,
    /// The first-run walkthrough taught again on the next drive.
    pub first_run: bool,
    /// Open Touch gestures over the terminal: the iPhone and iPad settings
    /// screen, which a desktop build's Controls list leaves out.
    pub touch_gestures: bool,
    /// Owe the message at start about the radio stations again, with every
    /// station pack cut from the music pack absent, and open it.
    pub radio_packs_notice: bool,
    /// Tilt steering on or off (Touch gestures, Tilt steering). The agent
    /// server's `tilt` tool is the phone's motion sensor.
    pub tilt_steering: Option<bool>,
    /// Play as an iPhone (true) or as this desktop again (false): the phone's
    /// menus, rows and help, starting with no hardware keyboard, so prompts
    /// name gestures. Applied before anything else in the scenario.
    pub phone: Option<bool>,
    /// The fatigue number, 0 to 100, set after `rested`.
    pub fatigue: Option<f64>,
    /// Sandbox HOS counters for a near-limit road start. These are staged
    /// before `start_at`, which carries the clock into the new drive.
    pub hos_driving_min: Option<f64>,
    pub hos_duty_min: Option<f64>,
    pub hos_since_break_min: Option<f64>,
    /// On-duty minutes on the cycle ledger (70 hours in 8 days), all of it
    /// ending now, with no restart under way.
    pub hos_cycle_min: Option<f64>,
    /// Off-duty minutes already rested in a row toward the cycle restart,
    /// set after `hos_cycle_min`.
    pub hos_restart_off_min: Option<f64>,
    /// Safe-parking grace after receiver unloading ("inactive" or "active").
    pub safe_parking_grace: Option<ff_core::sim::hos::SafeParkingGrace>,
    /// The co-driver's own logbook counters, the way the `hos_` ones stage
    /// the player's: put on the load in progress if it has a co-driver, and
    /// on the next co-driver paired otherwise.
    pub co_driver_hos: CoDriverHos,
    /// Drop any load in progress so the career is parked at the terminal.
    pub clear_load: bool,
    pub market_seed: Option<i64>,
    pub board_seed: Option<i64>,
    /// A load the next dispatch board adds as its last row: a city, or a
    /// facility by name ("SCI Cross Dock") for a load delivered there.
    pub board_load_to: Option<String>,
    /// Force a planned two-load tour onto the next dispatch board built.
    pub force_tour_offer: Option<bool>,
    /// Stage the planned two-load tour state (`inactive`, `first_leg_active`,
    /// `second_leg_waiting`, `second_leg_active`).
    pub planned_tour: Option<ff_core::models::jobs::tour::PlannedTourState>,
    /// Stage the personal destination request: `"none"`, a city name/key,
    /// `"working_toward:<city>"`, or `"arrived:<city>"`.
    pub destination_goal: Option<String>,
    /// Stage the owner-operator personal road trip state.
    pub personal_travel: Option<ff_core::sim::hos::PersonalTravelState>,
    /// The city the truck delivered from to get here: the lane memory reads
    /// as one delivery from there to the parked city, which is what shapes
    /// the next board (the straight return damped, lanes recent both ways).
    pub came_from: Option<String>,
    /// Settings by field name, applied to this session.
    pub settings: Map<String, Value>,
    /// The driver window every drive from here on starts with: `Some(true)`
    /// all the way down, `Some(false)` up.
    pub window_down: Option<bool>,
    /// Starting windshield wipers, blower fan/mode, glass band/issue, clarity,
    /// frost, and interior fog for every drive.
    pub wipers: Option<ff_core::sim::cab::Wipers>,
    pub fan: Option<ff_core::sim::cab::FanSpeed>,
    pub climate_mode: Option<ff_core::sim::cab::ClimateMode>,
    pub glass: Option<ff_core::sim::cab::Glass>,
    pub clarity: Option<f64>,
    pub glass_issue: Option<ff_core::sim::cab::GlassIssue>,
    pub frost: Option<f64>,
    pub fog: Option<f64>,
    /// The road surface every drive from here on keeps: `Some(true)` jointed
    /// the whole way, `Some(false)` smooth.
    pub road_jointed: Option<bool>,
    /// The tires' song every drive from here on holds, over what the layer
    /// reads.
    pub tire_song: Option<HeldSong>,
    /// The simulated sky every drive from here on starts under:
    /// `Some(Some(kind))` forced, `Some(None)` free (`parse_weather`).
    pub weather: Option<Option<WeatherKind>>,
    /// Initial ABS, drive-traction, single-trailer sway, and mirror-glance
    /// states staged onto each new drive.
    pub abs: Option<ff_core::sim::vehicle::AbsState>,
    pub drive_traction: Option<ff_core::sim::vehicle::DriveTractionState>,
    /// Whether the stopped truck can climb its grade (`ClimbState`).
    pub climb: Option<ff_core::sim::vehicle::ClimbState>,
    pub trailer_sway: Option<ff_core::sim::vehicle::TrailerSwayState>,
    pub mirror_glance: Option<ff_core::sim::mirror_glance::MirrorGlance>,
    pub predictive_cruise: Option<ff_core::sim::predictive_cruise::PredictiveCruiseState>,
    pub assisted_lane_change: Option<ff_core::sim::lane_change_assist::AssistedLaneChange>,
    pub lane_keep_availability: Option<ff_core::sim::lane_keep_status::LaneKeepAvailability>,
    /// The calendar date the career shows, as (month, day): what dated
    /// rules read (spring weight limits, the Whittier tunnel's seasons).
    /// Career time, deadlines and hours of service do not move.
    pub date: Option<(u32, u32)>,
    /// The driver newspaper: `Some(Some(path))` holds the issue in that file
    /// (the site's body, version 1), `Some(None)` holds none.
    pub newspaper: Option<Option<String>>,
    /// The rap station's pack: `Some(Some(path))` installs that local file
    /// as the pack (it must be the pinned one to count), `Some(None)`
    /// leaves the pack out and the choice unanswered. No network either way.
    pub rap_pack: Option<Option<String>>,
    /// Station packs by slug: `installed`, `absent`, or a local file to
    /// install. `absent` also works on a pack still inside `music.pak`: the
    /// dial and the fallback then treat it as missing. No network.
    pub radio_packs: Vec<(ff_core::radio_packs::RadioPack, String)>,
}

/// A `date` field: "MM-DD", such as "05-01".
fn parse_date(value: &str) -> Result<(u32, u32), String> {
    let bad = || format!("date must be MM-DD, such as 05-01, not {value:?}");
    let (month, day) = value.split_once('-').ok_or_else(bad)?;
    let (month, day) = (
        month.trim().parse::<u32>().map_err(|_| bad())?,
        day.trim().parse::<u32>().map_err(|_| bad())?,
    );
    // 2001, the career calendar's own year: no February 29.
    chrono::NaiveDate::from_ymd_opt(2001, month, day).ok_or_else(bad)?;
    Ok((month, day))
}

/// Career hours (from the March 21 anchor) that fall on this date.
fn date_game_hours((month, day): (u32, u32)) -> f64 {
    use chrono::Datelike;
    let ordinal =
        chrono::NaiveDate::from_ymd_opt(2001, month, day).map_or(1, |date| date.ordinal()) as f64;
    // `day_of_year` reads as the ordinal: hour 0 is day 80, March 21.
    (ordinal - ff_core::sim::season::CAREER_START_DAY_OF_YEAR).rem_euclid(365.0) * 24.0
}

/// A `weather` field: a condition by name ("snow", "ice", "cloudy",
/// "heavy_rain", or its spoken value such as "freezing rain") to force, or
/// "free" to unlock the sky.
pub fn parse_weather(value: &str) -> Result<Option<WeatherKind>, String> {
    let value = value.trim().to_lowercase();
    if value == "free" {
        return Ok(None);
    }
    WeatherKind::ALL
        .into_iter()
        .find(|kind| kind.name().to_lowercase() == value || kind.value() == value)
        .map(Some)
        .ok_or_else(|| {
            let names: Vec<String> = WeatherKind::ALL
                .iter()
                .map(|kind| kind.name().to_lowercase())
                .collect();
            format!("weather must be free or one of {}", names.join(", "))
        })
}

fn number(args: &Map<String, Value>, key: &str) -> Result<Option<f64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .map(Some)
            .ok_or_else(|| format!("{key} must be a number")),
    }
}

fn integer(args: &Map<String, Value>, key: &str) -> Result<Option<i64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_i64()
            .map(Some)
            .ok_or_else(|| format!("{key} must be a whole number")),
    }
}

fn text(args: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(Some)
            .ok_or_else(|| format!("{key} must be text")),
    }
}

/// A text field where an empty string means "blank" rather than an error.
fn text_or_blank(args: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .map(|s| Some(s.trim().to_string()))
            .ok_or_else(|| format!("{key} must be text")),
    }
}

impl Scenario {
    /// Read the tool's arguments, refusing anything malformed with a
    /// sentence the agent can act on.
    pub fn from_json(args: &Map<String, Value>) -> Result<Scenario, String> {
        let endorsements = match args.get("endorsements") {
            None | Some(Value::Null) => None,
            Some(Value::Array(items)) => Some(
                items
                    .iter()
                    .map(|item| {
                        item.as_str()
                            .map(|s| s.trim().to_lowercase())
                            .ok_or_else(|| "endorsements must be a list of names".to_string())
                    })
                    .collect::<Result<Vec<String>, String>>()?,
            ),
            Some(_) => return Err("endorsements must be a list of names".to_string()),
        };
        if let Some(list) = &endorsements {
            let known: Vec<&str> = credential_keys().collect();
            for key in list {
                if !known.contains(&key.as_str()) {
                    return Err(format!(
                        "unknown endorsement {key}; the catalog has {}",
                        known.join(", ")
                    ));
                }
            }
        }
        let window_down = match text(args, "window")?.as_deref() {
            None => None,
            Some("down") => Some(true),
            Some("up") => Some(false),
            Some(other) => return Err(format!("window must be up or down, not {other}")),
        };
        let wipers = match text(args, "wipers")?.as_deref() {
            None => None,
            Some(tag) => match ff_core::sim::cab::Wipers::from_tag(tag) {
                Some(w) => Some(w),
                None => {
                    return Err(format!(
                        "wipers must be off, intermittent, low or high, not {tag}"
                    ));
                }
            },
        };
        let fan = match text(args, "fan")?.as_deref() {
            None => None,
            Some(tag) => match ff_core::sim::cab::FanSpeed::from_tag(tag) {
                Some(f) => Some(f),
                None => {
                    return Err(format!("fan must be off, low, medium or high, not {tag}"));
                }
            },
        };
        let climate_mode = match text(args, "climate_mode")?.as_deref() {
            None => None,
            Some(tag) => match ff_core::sim::cab::ClimateMode::from_tag(tag) {
                Some(m) => Some(m),
                None => {
                    return Err(format!("climate_mode must be heat or ac, not {tag}"));
                }
            },
        };
        let glass = match text(args, "glass")?.as_deref() {
            None => None,
            Some(tag) => match ff_core::sim::cab::Glass::from_tag(tag) {
                Some(g) => Some(g),
                None => return Err(format!("glass must be clear, hazy or blocked, not {tag}")),
            },
        };
        let clarity = match number(args, "clarity")? {
            None => None,
            Some(c) if (0.0..=1.0).contains(&c) => Some(c),
            Some(c) => return Err(format!("clarity must be between 0 and 1, not {c}")),
        };
        let glass_issue = match text(args, "glass_issue")?.as_deref() {
            None => None,
            Some(tag) => match ff_core::sim::cab::GlassIssue::from_tag(tag) {
                Some(issue) => Some(issue),
                None => {
                    return Err(format!(
                        "glass_issue must be clear, wet, fogging or frosting, not {tag}"
                    ));
                }
            },
        };
        let frost = match number(args, "frost")? {
            None => None,
            Some(v) if (0.0..=1.0).contains(&v) => Some(v),
            Some(v) => return Err(format!("frost must be between 0 and 1, not {v}")),
        };
        let fog = match number(args, "fog")? {
            None => None,
            Some(v) if (0.0..=1.0).contains(&v) => Some(v),
            Some(v) => return Err(format!("fog must be between 0 and 1, not {v}")),
        };
        let road_jointed = match text(args, "road_surface")?.as_deref() {
            None => None,
            Some("jointed") => Some(true),
            Some("smooth") => Some(false),
            Some(other) => {
                return Err(format!(
                    "road_surface must be jointed or smooth, not {other}"
                ))
            }
        };
        let tire_song = match text(args, "tire_song")?.as_deref() {
            None => None,
            Some(name) => Some(
                HeldSong::from_name(name)
                    .ok_or_else(|| format!("tire_song must be quiet or hum, not {name}"))?,
            ),
        };
        let weather = text(args, "weather")?
            .map(|value| parse_weather(&value))
            .transpose()?;
        let abs = match text(args, "abs")?.as_deref() {
            None => None,
            Some("inactive") => Some(ff_core::sim::vehicle::AbsState::Inactive),
            Some("modulating") => {
                Some(ff_core::sim::vehicle::AbsState::Modulating { phase_s: 0.0 })
            }
            Some(other) => return Err(format!("abs must be inactive or modulating, not {other}")),
        };
        let drive_traction = match text(args, "drive_traction")?.as_deref() {
            None => None,
            Some("grip") => Some(ff_core::sim::vehicle::DriveTractionState::Grip),
            Some("spinning") => Some(ff_core::sim::vehicle::DriveTractionState::Spinning),
            Some(other) => {
                return Err(format!(
                    "drive_traction must be grip or spinning, not {other}"
                ))
            }
        };
        let climb = match text(args, "climb")?.as_deref() {
            None => None,
            Some(label) => Some(
                ff_core::sim::vehicle::ClimbState::from_label(label)
                    .ok_or_else(|| format!("climb must be able or cannot_climb, not {label}"))?,
            ),
        };
        let trailer_sway = match text(args, "trailer_sway")?.as_deref() {
            None => None,
            Some("steady") => Some(ff_core::sim::vehicle::TrailerSwayState::Steady),
            Some("swaying") => Some(ff_core::sim::vehicle::TrailerSwayState::Swaying),
            Some("off_tracking") => Some(ff_core::sim::vehicle::TrailerSwayState::OffTracking),
            Some(other) => {
                return Err(format!(
                    "trailer_sway must be steady, swaying or off_tracking, not {other}"
                ))
            }
        };
        let mirror_glance = match text(args, "mirror_glance")?.as_deref() {
            None => None,
            Some("forward") => Some(ff_core::sim::mirror_glance::MirrorGlance::Forward),
            Some("left") => Some(ff_core::sim::mirror_glance::MirrorGlance::Left {
                remaining_s: ff_core::sim::mirror_glance::MIRROR_GLANCE_DURATION_S,
            }),
            Some("right") => Some(ff_core::sim::mirror_glance::MirrorGlance::Right {
                remaining_s: ff_core::sim::mirror_glance::MIRROR_GLANCE_DURATION_S,
            }),
            Some(other) => {
                return Err(format!(
                    "mirror_glance must be forward, left or right, not {other}"
                ))
            }
        };
        let predictive_cruise = match text(args, "predictive_cruise")?.as_deref() {
            None => None,
            Some(tag) => match ff_core::sim::predictive_cruise::PredictiveCruiseState::from_tag(tag)
            {
                Some(state) => Some(state),
                None => {
                    return Err(format!(
                        "predictive_cruise must be cruising, building_for_climb, holding_crest, jake_anticipating or resuming_smooth, not {tag}"
                    ))
                }
            },
        };
        let assisted_lane_change =
            match text(args, "assisted_lane_change")?.as_deref() {
                None => None,
                Some(tag) => {
                    match ff_core::sim::lane_change_assist::AssistedLaneChange::from_tag(tag) {
                    Some(state) => Some(state),
                    None => {
                        return Err(format!(
                            "assisted_lane_change must be idle, blind_spot_left, blind_spot_right, waiting_for_gap_left, waiting_for_gap_right, gliding_left or gliding_right, not {tag}"
                        ))
                    }
                }
                }
            };
        let lane_keep_availability = match text(args, "lane_keep_availability")?.as_deref() {
            None => None,
            Some(tag) => {
                match ff_core::sim::lane_keep_status::LaneKeepAvailability::from_tag(tag) {
                    Some(state) => Some(state),
                    None => {
                        return Err(format!(
                        "lane_keep_availability must be off, active or dropped_out_snow, not {tag}"
                    ))
                    }
                }
            }
        };
        let radio_packs = match args.get("radio_packs") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Object(map)) => {
                let mut packs = Vec::new();
                for (slug, value) in map {
                    let pack = ff_core::radio_packs::RadioPack::from_slug(slug)
                        .ok_or_else(|| format!("radio_packs: no pack called {slug}"))?;
                    let value = value
                        .as_str()
                        .ok_or_else(|| format!("radio_packs.{slug} must be a string"))?;
                    packs.push((pack, value.to_string()));
                }
                packs
            }
            Some(_) => return Err("radio_packs must be an object of slug to state".to_string()),
        };
        let mut settings = match args.get("settings") {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(map)) => map.clone(),
            Some(_) => return Err("settings must be an object of name to value".to_string()),
        };
        if let Some(mode) = text(args, "driving_physics")? {
            let tag = mode.to_lowercase();
            if ff_core::settings::DrivingPhysicsMode::from_tag(&tag).is_none() {
                return Err(format!(
                    "driving_physics must be chill or realistic, not {mode}"
                ));
            }
            settings.insert("driving_physics".to_string(), Value::String(tag));
        }
        let hour = number(args, "hour")?;
        if let Some(hour) = hour {
            if !(0.0..24.0).contains(&hour) {
                return Err("hour must be from 0 up to 24".to_string());
            }
        }
        let level = integer(args, "level")?;
        if let Some(level) = level {
            if !(1..=MAX_CAREER_LEVEL).contains(&level) {
                return Err(format!("level must be from 1 to {MAX_CAREER_LEVEL}"));
            }
        }
        let xp = number(args, "xp")?;
        if xp.is_some_and(|xp| !(0.0..=10_000_000.0).contains(&xp)) {
            return Err("xp must be from 0 to 10,000,000".to_string());
        }
        for key in [
            "fuel_pct",
            "damage_pct",
            "tire_wear_pct",
            "brake_wear_pct",
            "chain_wear_pct",
            "fatigue",
        ] {
            if let Some(pct) = number(args, key)? {
                if !(0.0..=100.0).contains(&pct) {
                    return Err(format!("{key} must be from 0 to 100"));
                }
            }
        }
        for key in ["citations", "out_of_service_events"] {
            if let Some(count) = integer(args, key)? {
                if count < 0 {
                    return Err(format!("{key} must be zero or more"));
                }
            }
        }
        for key in [
            "hos_driving_min",
            "hos_duty_min",
            "hos_since_break_min",
            "hos_cycle_min",
            "hos_restart_off_min",
            "co_driver_driving_min",
            "co_driver_duty_min",
            "co_driver_since_break_min",
            "co_driver_rest_min",
        ] {
            if let Some(minutes) = number(args, key)? {
                if minutes < 0.0 {
                    return Err(format!("{key} must be zero or more"));
                }
            }
        }
        let mut business = match text(args, "business")? {
            None => None,
            Some(word) => Some(match word.to_lowercase().as_str() {
                "company" | "company_driver" => BusinessStage::CompanyDriver,
                "leased" | "leased_owner_operator" => BusinessStage::LeasedOn,
                "independent" | "independent_authority" | "authority" => {
                    BusinessStage::OwnAuthority
                }
                other => {
                    return Err(format!(
                        "business must be company, leased or independent, not {other}"
                    ))
                }
            }),
        };
        if let Some(key) = text(args, "business_stage")? {
            business = Some(BusinessStage::from_key(&key.to_lowercase()).ok_or_else(|| {
                format!(
                    "business_stage must be company_driver, company_by_choice, leased_on, \
                     leased_on_prepared or own_authority, not {key}"
                )
            })?);
        }
        let owned_trucks = match args.get("owned_trucks") {
            None | Some(Value::Null) => None,
            Some(Value::Array(items)) => {
                let mut keys = Vec::new();
                for item in items {
                    let key = item
                        .as_str()
                        .ok_or("owned_trucks must be a list of truck keys")?;
                    if truck_model(key).is_none() {
                        return Err(format!("unknown truck {key}"));
                    }
                    keys.push(key.to_string());
                }
                Some(keys)
            }
            Some(_) => return Err("owned_trucks must be a list of truck keys".to_string()),
        };
        let trailer_programs = match args.get("trailer_programs") {
            None | Some(Value::Null) => None,
            Some(Value::Array(items)) => {
                let mut keys = Vec::new();
                for item in items {
                    let key = item
                        .as_str()
                        .ok_or("trailer_programs must be a list of trailer keys")?;
                    if ff_core::models::trailers::trailer_type(key).is_none() {
                        return Err(format!("unknown trailer program {key}"));
                    }
                    keys.push(key.to_string());
                }
                Some(keys)
            }
            Some(_) => return Err("trailer_programs must be a list of trailer keys".to_string()),
        };
        let carrier = text(args, "carrier")?;
        if let Some(key) = &carrier {
            // A carrier, or a start option's key (an owner-operator start
            // has no carrier record of its own).
            let start = ff_core::models::start_options::all_start_options()
                .into_iter()
                .any(|option| option.key == *key);
            if ff_core::models::carriers::carrier(key).is_none() && !start {
                return Err(format!("no carrier with the key {key}"));
            }
        }
        let carryover = match text(args, "carryover")? {
            None => None,
            Some(key) => Some(
                ff_core::models::carryover::Carryover::from_key(&key.to_lowercase()).ok_or_else(
                    || {
                        format!(
                            "carryover must be native, settled or carrier_choice_due, not {key}"
                        )
                    },
                )?,
            ),
        };
        let border_authority = match text(args, "border_authority")? {
            None => None,
            Some(key) => {
                let ready_in = number(args, "border_authority_ready_in_h")?.unwrap_or(240.0);
                if ready_in < 0.0 {
                    return Err("border_authority_ready_in_h must be zero or more".to_string());
                }
                // The approval hour is placed from the career clock once the
                // rest of the scenario has moved it (see `apply`).
                Some(
                    ff_core::models::border_authority::BorderAuthority::from_key(
                        &key.to_lowercase(),
                        ready_in,
                    )
                    .ok_or_else(|| {
                        format!("border_authority must be not_held, pending or held, not {key}")
                    })?,
                )
            }
        };
        Ok(Scenario {
            border_authority,
            carrier,
            home_city: text_or_blank(args, "home_city")?,
            carrier_home_time: text_or_blank(args, "carrier_home_time")?
                .map(|key| {
                    CarrierHomeTime::from_key(&key)
                        .ok_or_else(|| format!("unknown carrier_home_time {key}"))
                })
                .transpose()?,
            first_delivery_city: text_or_blank(args, "first_delivery_city")?,
            copied_from_1_9: args
                .get("copied_from_1_9")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            carryover,
            name: text(args, "name")?,
            city: text(args, "city")?,
            level,
            xp,
            banked_levels_heard: args.get("banked_levels_heard").and_then(Value::as_bool),
            deliveries: integer(args, "deliveries")?,
            total_miles: number(args, "total_miles")?,
            money: number(args, "money")?,
            reputation: number(args, "reputation")?,
            business,
            owned_trucks,
            trailer_programs,
            endorsements,
            hour,
            fuel_pct: number(args, "fuel_pct")?,
            damage_pct: number(args, "damage_pct")?,
            tire_wear_pct: number(args, "tire_wear_pct")?,
            brake_wear_pct: number(args, "brake_wear_pct")?,
            chains: args.get("chains").and_then(Value::as_bool),
            chain_wear_pct: number(args, "chain_wear_pct")?,
            chain_repair_links: integer(args, "chain_repair_links")?,
            citations: integer(args, "citations")?,
            cdl_suspended_h: number(args, "cdl_suspended_h")?,
            cdl_status: match text(args, "cdl_status")? {
                None => None,
                Some(word) => match word.to_lowercase().as_str() {
                    w @ ("suspended" | "disqualified" | "lifetime" | "clear") => Some(w.to_string()),
                    other => {
                        return Err(format!(
                            "cdl_status must be suspended, disqualified, lifetime or clear, not {other}"
                        ))
                    }
                },
            },
            out_of_service_events: integer(args, "out_of_service_events")?,
            rested: args.get("rested").and_then(Value::as_bool).unwrap_or(false),
            first_run: args
                .get("first_run")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            touch_gestures: args
                .get("touch_gestures")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            radio_packs_notice: args
                .get("radio_packs_notice")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            tilt_steering: args.get("tilt_steering").and_then(Value::as_bool),
            phone: args.get("phone").and_then(Value::as_bool),
            fatigue: number(args, "fatigue")?,
            hos_driving_min: number(args, "hos_driving_min")?,
            hos_duty_min: number(args, "hos_duty_min")?,
            hos_since_break_min: number(args, "hos_since_break_min")?,
            hos_cycle_min: number(args, "hos_cycle_min")?,
            hos_restart_off_min: number(args, "hos_restart_off_min")?,
            safe_parking_grace: match text(args, "safe_parking_grace")?.as_deref() {
                None => None,
                Some(word) => match word.to_lowercase().as_str() {
                    "inactive" => Some(ff_core::sim::hos::SafeParkingGrace::Inactive),
                    "active" => Some(ff_core::sim::hos::SafeParkingGrace::Active),
                    other => {
                        return Err(format!(
                            "safe_parking_grace must be inactive or active, not {other}"
                        ))
                    }
                },
            },
            co_driver_hos: CoDriverHos {
                driving_min: number(args, "co_driver_driving_min")?,
                duty_min: number(args, "co_driver_duty_min")?,
                since_break_min: number(args, "co_driver_since_break_min")?,
                rest_min: number(args, "co_driver_rest_min")?,
            },
            clear_load: args
                .get("clear_load")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            market_seed: integer(args, "market_seed")?,
            board_seed: integer(args, "board_seed")?,
            board_load_to: text(args, "board_load_to")?,
            force_tour_offer: args.get("force_tour_offer").and_then(Value::as_bool),
            planned_tour: match text(args, "planned_tour")?.as_deref() {
                None => None,
                Some(word) => match word.to_lowercase().as_str() {
                    "inactive" => Some(ff_core::models::jobs::tour::PlannedTourState::Inactive),
                    "first_leg_active" => {
                        Some(ff_core::models::jobs::tour::PlannedTourState::FirstLegActive)
                    }
                    "second_leg_waiting" => {
                        Some(ff_core::models::jobs::tour::PlannedTourState::SecondLegWaiting)
                    }
                    "second_leg_active" => {
                        Some(ff_core::models::jobs::tour::PlannedTourState::SecondLegActive)
                    }
                    other => {
                        return Err(format!(
                            "planned_tour must be inactive, first_leg_active, \
                             second_leg_waiting or second_leg_active, not {other}"
                        ))
                    }
                },
            },
            destination_goal: match args.get("destination_goal") {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) => {
                    let raw = s.trim();
                    let lower = raw.to_ascii_lowercase();
                    if raw.is_empty() || lower == "none" {
                        Some("none".to_string())
                    } else if let Some(rest) = lower
                        .strip_prefix("working_toward:")
                        .map(|_| &raw["working_toward:".len()..])
                    {
                        if rest.trim().is_empty() {
                            return Err("destination_goal working_toward requires a city".to_string());
                        }
                        Some(format!("working_toward:{}", rest.trim()))
                    } else if let Some(rest) = lower
                        .strip_prefix("arrived:")
                        .map(|_| &raw["arrived:".len()..])
                    {
                        if rest.trim().is_empty() {
                            return Err("destination_goal arrived requires a city".to_string());
                        }
                        Some(format!("arrived:{}", rest.trim()))
                    } else {
                        Some(raw.to_string())
                    }
                }
                Some(_) => return Err("destination_goal must be text".to_string()),
            },
            personal_travel: match text(args, "personal_travel")?.as_deref() {
                None => None,
                Some(word) => match word.to_ascii_lowercase().as_str() {
                    "inactive" => Some(ff_core::sim::hos::PersonalTravelState::Inactive),
                    "road_trip_active" => {
                        Some(ff_core::sim::hos::PersonalTravelState::RoadTripActive)
                    }
                    "road_trip_on_hours" => {
                        Some(ff_core::sim::hos::PersonalTravelState::RoadTripOnHours)
                    }
                    "rest_required_before_dispatch" => {
                        Some(ff_core::sim::hos::PersonalTravelState::RestRequiredBeforeDispatch)
                    }
                    other => {
                        return Err(format!(
                            "personal_travel must be inactive, road_trip_active, road_trip_on_hours \
                             or rest_required_before_dispatch, not {other}"
                        ))
                    }
                },
            },
            came_from: text(args, "came_from")?,
            settings,
            window_down,
            wipers,
            fan,
            climate_mode,
            glass,
            clarity,
            glass_issue,
            frost,
            fog,
            road_jointed,
            tire_song,
            weather,
            abs,
            drive_traction,
            climb,
            trailer_sway,
            mirror_glance,
            predictive_cruise,
            assisted_lane_change,
            lane_keep_availability,
            date: text(args, "date")?
                .map(|value| parse_date(&value))
                .transpose()?,
            newspaper: text(args, "newspaper")?.map(|value| match value.as_str() {
                "none" => None,
                _ => Some(value),
            }),
            rap_pack: text(args, "rap_pack")?.map(|value| match value.as_str() {
                "none" => None,
                _ => Some(value),
            }),
            radio_packs,
        })
    }

    /// True when nothing at all was asked for.
    pub fn is_empty(&self) -> bool {
        *self == Scenario::default()
    }
}

/// Put the co-driver's counters on the load in progress, when it has a
/// co-driver: the snapshot always holds their logbook as the one off the
/// wheel, so the resumed drive starts with it. None when the load in
/// progress has no co-driver, or there is none.
fn stage_co_driver_hos(p: &mut Profile, staged: &CoDriverHos) -> Option<String> {
    let team = p
        .active_trip
        .as_mut()
        .and_then(|trip| trip.get_mut("team"))
        .and_then(Value::as_object_mut);
    let team = team?;
    let mut hos = team
        .get("co_driver_hos")
        .map(HosClock::from_dict)
        .unwrap_or_default();
    staged.apply(&mut hos);
    let note = staged.note(&hos);
    team.insert("co_driver_hos".to_string(), hos.to_dict());
    Some(note)
}

/// A career to stage on when none is loaded: a bench career, one delivery
/// in so dispatch treats it as a working driver, tutorial teaching done so
/// the speech ladder runs as configured.
fn fresh_career(world: &World, scenario: &Scenario) -> Result<Profile, String> {
    let city = scenario.city.as_deref().unwrap_or("Topeka");
    let key = resolve_city_forgiving(world, city);
    if !world.cities.contains_key(&key) {
        return Err(format!("no city called {city}"));
    }
    let mut profile = Profile::named_in(scenario.name.as_deref().unwrap_or("Playtest"), &key);
    profile.tutorial_done = true;
    profile.career.deliveries = 1;
    Ok(profile)
}

/// Put the career in the situation asked for. Returns what changed, one
/// sentence per part, for the agent to hear back.
pub fn apply(ctx: &mut GameContext, scenario: &Scenario) -> Result<Vec<String>, String> {
    let mut notes: Vec<String> = Vec::new();
    let mut pending_co_driver = None;
    let world = ctx.world;
    if ctx.profile.is_none() {
        ctx.profile = Some(fresh_career(world, scenario)?);
        notes.push("A bench career was created for the scenario.".to_string());
    }
    if scenario.clear_load {
        let p = ctx.profile.as_mut().expect("just ensured");
        if p.active_trip.take().is_some() {
            notes.push("The load in progress was dropped; the career is parked.".to_string());
        }
    }
    if let Some(city) = &scenario.city {
        if !world
            .cities
            .contains_key(&resolve_city_forgiving(world, city))
        {
            return Err(format!("no city called {city}"));
        }
        if ctx
            .profile
            .as_ref()
            .is_some_and(|p| p.active_trip.is_some())
        {
            return Err(
                "a load is in progress; pass clear_load: true to drop it before moving the career"
                    .to_string(),
            );
        }
        notes.extend(apply_city(ctx, city));
    }
    {
        let p = ctx.profile.as_mut().expect("ensured above");
        if scenario.city.is_some()
            || scenario.home_city.is_some()
            || scenario.business.is_some()
            || scenario.carrier_home_time.is_some()
        {
            p.apply_carrier_home_time(world, HomeTimeEvent::ReturnToWork);
        }
        if let Some(level) = scenario.level {
            let level = level.clamp(1, MAX_CAREER_LEVEL) as usize;
            p.career.xp = LEVEL_XP[level - 1];
            notes.push(format!("Level {level}."));
        }
        if let Some(xp) = scenario.xp {
            p.career.xp = xp;
            notes.push(format!(
                "{} experience, level {}.",
                fmt_grouped(xp, 0),
                p.career.level()
            ));
        }
        if scenario.level.is_some() || scenario.xp.is_some() {
            p.career.banked_levels_heard = scenario.banked_levels_heard.unwrap_or(true);
        } else if let Some(heard) = scenario.banked_levels_heard {
            p.career.banked_levels_heard = heard;
        }
        if let Some(miles) = scenario.total_miles {
            p.career.total_miles = miles.max(0.0);
            notes.push(format!(
                "{} lifetime miles.",
                fmt_grouped(miles.max(0.0), 0)
            ));
        }
        if let Some(deliveries) = scenario.deliveries {
            p.career.deliveries = deliveries.max(0);
            notes.push(format!("{} deliveries behind them.", deliveries.max(0)));
        }
        if let Some(money) = scenario.money {
            p.set_money(money);
            notes.push(format!("{} dollars in hand.", fmt_grouped(money, 0)));
        }
        if let Some(reputation) = scenario.reputation {
            p.career.reputation = reputation;
            notes.push(format!("Reputation {reputation}."));
        }
        if let Some(stage) = scenario.business {
            p.set_business_stage(stage);
            notes.push(format!("Business stage {}.", stage.key()));
        }
        if let Some(programs) = &scenario.trailer_programs {
            p.trailer_programs = programs.clone();
            notes.push(format!("Trailer programs {}.", programs.join(", ")));
        }
        if let Some(trucks) = &scenario.owned_trucks {
            p.owned_trucks = trucks.clone();
            for key in trucks {
                if let Some(model) = truck_model(key) {
                    p.provision_truck_condition(key, Some(model.specs.fuel_tank_gal));
                }
            }
            if let Some(first) = trucks.first() {
                p.truck = first.clone();
            }
            notes.push(if trucks.is_empty() {
                "No tractors owned.".to_string()
            } else {
                format!("Tractors owned: {}.", trucks.join(", "))
            });
        }
        for (city, field) in [
            (&scenario.home_city, "home city"),
            (&scenario.first_delivery_city, "first delivery city"),
        ] {
            let Some(city) = city else {
                continue;
            };
            let key = if city.trim().is_empty() {
                String::new()
            } else {
                let key = resolve_city_forgiving(world, city);
                if !world.cities.contains_key(&key) {
                    return Err(format!("no city called {city}"));
                }
                key
            };
            notes.push(if key.is_empty() {
                format!("No {field} on file.")
            } else {
                format!("The {field} is {}.", world.spoken_city(&key, Some(true)))
            });
            if field == "home city" {
                p.home_city = key;
            } else if key.is_empty() {
                p.achievement_stats.remove("home_city");
            } else {
                p.achievement_stats
                    .insert("home_city".to_string(), Value::from(key));
            }
        }
        if let Some(key) = &scenario.carrier {
            let name = ff_core::models::carriers::carrier(key)
                .map(|c| c.name.clone())
                .or_else(|| {
                    ff_core::models::start_options::all_start_options()
                        .into_iter()
                        .find(|option| option.key == *key)
                        .map(|option| option.carrier_name.to_string())
                })
                .unwrap_or_default();
            p.change_carrier(key, &name);
            notes.push(format!("Carrier {name}."));
        }
        if scenario.copied_from_1_9 {
            p.carryover = ff_core::models::carryover::Carryover::Native;
            p.carry_over_from_1_9();
            notes.push(format!(
                "Carried over from 1.9: {}; home terminal city {}.",
                p.carryover.key(),
                p.home_terminal_city
            ));
        }
        if let Some(state) = scenario.carryover {
            p.carryover = state;
            notes.push(format!("Carry-over {}.", state.key()));
        }
        if let Some(state) = scenario.carrier_home_time {
            let event = match state {
                CarrierHomeTime::Working => None,
                CarrierHomeTime::AtHomeTruckAtTerminal => {
                    Some(HomeTimeEvent::ParkAtTerminalAndGoHome)
                }
                CarrierHomeTime::AtHomeTruckAtHome => Some(HomeTimeEvent::ParkAtHomeAndGoHome),
            };
            if event.is_some_and(|event| !p.apply_carrier_home_time(world, event)) {
                return Err(format!(
                    "cannot stage carrier_home_time {} with this carrier, home and truck city",
                    state.key()
                ));
            }
            notes.push(format!("Carrier home time {}.", state.key()));
        }
        if let Some(endorsements) = &scenario.endorsements {
            p.career.purchased_endorsements = endorsements.clone();
            notes.push(if endorsements.is_empty() {
                "No bought endorsements.".to_string()
            } else {
                format!("Endorsements bought: {}.", endorsements.join(", "))
            });
        }
        if let Some(seed) = scenario.market_seed {
            // The whole market, not the seed alone: the multipliers a fresh
            // career drew from its own unseeded seed would otherwise stay.
            p.market = ff_core::models::market::Market::with_seed(seed);
            notes.push(format!("Market seed {seed}."));
        }
        if scenario.fuel_pct.is_some()
            || scenario.damage_pct.is_some()
            || scenario.tire_wear_pct.is_some()
            || scenario.brake_wear_pct.is_some()
        {
            let mut truck = TruckState::new(p.truck_specs());
            p.load_truck_condition(&mut truck);
            if let Some(pct) = scenario.fuel_pct {
                truck.fuel_gal = truck.specs.fuel_tank_gal * pct / 100.0;
                notes.push(format!("Fuel {} percent.", pct.round()));
            }
            if let Some(pct) = scenario.damage_pct {
                truck.damage_pct = pct;
                notes.push(format!("Truck damage {} percent.", pct.round()));
            }
            if let Some(pct) = scenario.tire_wear_pct {
                truck.tire_wear_pct = pct;
                notes.push(format!("Tire wear {} percent.", pct.round()));
            }
            if let Some(pct) = scenario.brake_wear_pct {
                truck.brake_wear_pct = pct;
                notes.push(format!("Brake wear {} percent.", pct.round()));
            }
            p.store_truck_condition(&truck);
            // A slip-seating company driver is handed a yard spare per load,
            // each with its own record, so the next drive may read a different
            // key than the one just written. The sandbox asked for THIS truck
            // state: give every spare the same one.
            let fields: Vec<(&str, f64)> = [
                ("fuel_gal", Some(truck.fuel_gal)),
                ("damage_pct", scenario.damage_pct),
                ("tire_wear_pct", scenario.tire_wear_pct),
                ("brake_wear_pct", scenario.brake_wear_pct),
            ]
            .into_iter()
            .filter_map(|(key, value)| value.map(|v| (key, v)))
            .collect();
            for record in p.truck_conditions.values_mut() {
                for (key, value) in &fields {
                    record.insert((*key).to_string(), Value::from(*value));
                }
            }
        }
        if scenario.chains.is_some()
            || scenario.chain_wear_pct.is_some()
            || scenario.chain_repair_links.is_some()
        {
            // Every truck record, for the same reason as the wear meters.
            let fields: Vec<(&str, Value)> = [
                ("chains_owned", scenario.chains.map(Value::from)),
                ("chain_wear_pct", scenario.chain_wear_pct.map(Value::from)),
                (
                    "chain_repair_links",
                    scenario.chain_repair_links.map(|n| Value::from(n.max(0))),
                ),
            ]
            .into_iter()
            .filter_map(|(key, value)| value.map(|v| (key, v)))
            .collect();
            if let Some(owned) = scenario.chains {
                p.set_chains_owned(owned);
            }
            if let Some(pct) = scenario.chain_wear_pct {
                p.set_chain_wear_pct(pct);
            }
            if let Some(links) = scenario.chain_repair_links {
                p.set_chain_repair_links(links);
            }
            for record in p.truck_conditions.values_mut() {
                for (key, value) in &fields {
                    record.insert((*key).to_string(), value.clone());
                }
            }
            notes.push(format!(
                "Snow chains: {}, {} percent worn, {} spare links.",
                if p.chains_owned() { "aboard" } else { "none" },
                p.chain_wear_pct().round(),
                p.chain_repair_links()
            ));
        }
        // Dated now, so the safety record's window counts them.
        if let Some(count) = scenario.citations {
            p.driving_record.citations = count;
            p.driving_record.citation_times = vec![p.game_hours; count.max(0) as usize];
            notes.push(format!("Citations on the record: {count}."));
        }
        if let Some(hours) = scenario.cdl_suspended_h {
            p.driving_record.suspended_until_h = p.game_hours + hours.max(0.0);
            notes.push(format!("CDL suspended for {hours:.0} hours."));
        }
        if let Some(status) = scenario.cdl_status.as_deref() {
            use ff_core::models::enforcement::{SUSPENSION_LIFETIME, SUSPENSION_MAJOR};
            let record = &mut p.driving_record;
            match status {
                "clear" => {
                    record.lifetime_disqualified = false;
                    record.suspended_until_h = 0.0;
                    record.suspension_reason.clear();
                }
                "lifetime" => {
                    record.lifetime_disqualified = true;
                    record.suspension_reason = SUSPENSION_LIFETIME.to_string();
                }
                "disqualified" => {
                    record.lifetime_disqualified = false;
                    record.suspension_reason = SUSPENSION_MAJOR.to_string();
                }
                _ => {
                    record.lifetime_disqualified = false;
                    record.suspension_reason =
                        ff_core::models::enforcement::SUSPENSION_SERIOUS.to_string();
                }
            }
            notes.push(format!("CDL status {status}."));
        }
        if let Some(count) = scenario.out_of_service_events {
            p.out_of_service_events = count;
            p.driving_record.out_of_service_times = vec![p.game_hours; count.max(0) as usize];
            notes.push(format!("Out-of-service events: {count}."));
        }
        if scenario.first_run {
            p.tutorial_done = false;
            notes.push("The next drive teaches the first run.".to_string());
        }
        if scenario.rested {
            p.hos.sleep();
            p.fatigue = 0.0;
            notes.push("Fully rested; hours of service reset.".to_string());
        }
        if let Some(minutes) = scenario.hos_driving_min {
            p.hos.driving_min = minutes;
            notes.push(format!("HOS driving counter: {minutes:.0} minutes."));
        }
        if let Some(minutes) = scenario.hos_duty_min {
            p.hos.duty_min = minutes;
            notes.push(format!("HOS duty counter: {minutes:.0} minutes."));
        }
        if let Some(minutes) = scenario.hos_since_break_min {
            p.hos.since_break_min = minutes;
            notes.push(format!("HOS since-break counter: {minutes:.0} minutes."));
        }
        if let Some(minutes) = scenario.hos_cycle_min {
            p.hos.cycle_entries = vec![ff_core::sim::hos::CycleEntry {
                end_min: p.hos.cycle_clock_min,
                on_duty_min: minutes,
            }];
            p.hos.restart_off_min = 0.0;
            p.hos.warned.retain(|w| !w.starts_with("cycle:"));
            notes.push(format!("HOS cycle: {minutes:.0} minutes on duty."));
        }
        if let Some(minutes) = scenario.hos_restart_off_min {
            p.hos.restart_off_min = minutes;
            notes.push(format!("HOS restart: {minutes:.0} minutes off in a row."));
        }
        if let Some(grace) = scenario.safe_parking_grace {
            p.hos.safe_parking_grace = grace;
            notes.push(format!("Safe-parking grace {}.", grace.key()));
        }
        if let Some(city) = &scenario.came_from {
            let from = resolve_city_forgiving(world, city);
            if !world.cities.contains_key(&from) {
                return Err(format!("no city called {city}"));
            }
            let here = world.resolve_city_key(&p.current_city);
            p.recent_lanes = vec![format!("{from}:{here}")];
            notes.push(format!(
                "Came in from {}.",
                world.spoken_city(&from, Some(true))
            ));
        }
        if !scenario.co_driver_hos.is_empty() {
            match stage_co_driver_hos(p, &scenario.co_driver_hos) {
                Some(note) => notes.push(note),
                None => {
                    pending_co_driver = Some(scenario.co_driver_hos);
                    notes.push(
                        "The co-driver's logbook counters go on the next co-driver paired for \
                         a load."
                            .to_string(),
                    );
                }
            }
        }
        if let Some(date) = scenario.date {
            p.live_calendar = false;
            p.anchor_calendar_to(date_game_hours(date));
            notes.push(format!(
                "The calendar shows {}.",
                ff_core::sim::season::date_text(p.calendar_game_hours())
            ));
        }
        // Whatever the board showed before, it shows the new situation now.
        p.dispatch_board_cache = None;
    }
    if pending_co_driver.is_some() {
        ctx.playtest_co_driver_hos = pending_co_driver;
    }
    if let Some(hour) = scenario.hour {
        notes.extend(apply_clock(ctx, hour));
    }
    // After the clock, so a pending approval counts from the hour staged.
    if let Some(p) = ctx.profile.as_mut() {
        use ff_core::models::border_authority::BorderAuthority;
        let staged = match scenario.border_authority {
            Some(BorderAuthority::Pending {
                ready_at_h: ready_in,
            }) => Some(BorderAuthority::Pending {
                ready_at_h: p.game_hours + ready_in,
            }),
            Some(state) => Some(state),
            // A scenario that puts the career at own authority starts it
            // with no authority to leave the country.
            None if scenario.business.is_some() => Some(BorderAuthority::NotHeld),
            None => None,
        };
        if let Some(state) = staged {
            // Staged, not played into: the scenario sets the state directly.
            p.border_authority = state;
            p.dispatch_board_cache = None;
            notes.push(format!("Border authority {}.", state.key()));
        }
    }
    // After the clock: a jump past ten hours rests the driver, and the
    // fatigue asked for must be the one the scenario ends with.
    if let Some(fatigue) = scenario.fatigue {
        if let Some(p) = ctx.profile.as_mut() {
            p.fatigue = fatigue;
            notes.push(format!(
                "Fatigue {fatigue:.0} percent, {}.",
                Alertness::from_fatigue(fatigue).key()
            ));
        }
    }
    if let Some(down) = scenario.window_down {
        ctx.playtest_window_down = Some(down);
        notes.push(if down {
            "Drives start with the driver window down.".to_string()
        } else {
            "Drives start with the driver window up.".to_string()
        });
    }
    if let Some(wipers) = scenario.wipers {
        ctx.playtest_wipers = Some(wipers);
        notes.push(format!("Drives start with wipers {}.", wipers.name()));
    }
    if let Some(fan) = scenario.fan {
        ctx.playtest_fan = Some(fan);
        notes.push(format!("Drives start with fan {}.", fan.name()));
    }
    if let Some(mode) = scenario.climate_mode {
        ctx.playtest_climate_mode = Some(mode);
        notes.push(format!("Drives start with climate mode {}.", mode.name()));
    }
    if let Some(glass) = scenario.glass {
        ctx.playtest_glass = Some(glass);
        if scenario.clarity.is_none() {
            ctx.playtest_clarity = None;
        }
        if scenario.glass_issue.is_none() && scenario.frost.is_none() && scenario.fog.is_none() {
            ctx.playtest_glass_issue = None;
            ctx.playtest_frost = None;
            ctx.playtest_fog = None;
        }
        notes.push(format!("Drives start with windshield {}.", glass.name()));
    }
    if let Some(clarity) = scenario.clarity {
        ctx.playtest_clarity = Some(clarity);
        if scenario.glass.is_none() {
            ctx.playtest_glass = None;
        }
        if scenario.glass_issue.is_none() && scenario.frost.is_none() && scenario.fog.is_none() {
            ctx.playtest_glass_issue = None;
            ctx.playtest_frost = None;
            ctx.playtest_fog = None;
        }
        notes.push(format!(
            "Drives start with windshield clarity {clarity:.2}."
        ));
    }
    if scenario.glass_issue.is_some() || scenario.frost.is_some() || scenario.fog.is_some() {
        if scenario.glass.is_none() {
            ctx.playtest_glass = None;
        }
        if scenario.clarity.is_none() {
            ctx.playtest_clarity = None;
        }
        if let Some(issue) = scenario.glass_issue {
            ctx.playtest_glass_issue = Some(issue);
            if scenario.frost.is_none() {
                ctx.playtest_frost = None;
            }
            if scenario.fog.is_none() {
                ctx.playtest_fog = None;
            }
            notes.push(format!("Drives start with glass issue {}.", issue.name()));
        }
        if let Some(frost) = scenario.frost {
            ctx.playtest_frost = Some(frost);
            notes.push(format!("Drives start with frost {frost:.2}."));
        }
        if let Some(fog) = scenario.fog {
            ctx.playtest_fog = Some(fog);
            notes.push(format!("Drives start with interior fog {fog:.2}."));
        }
    }
    if let Some(song) = scenario.tire_song {
        ctx.playtest_tire_song = Some(song);
        notes.push(format!("Drives hold the tire song {}.", song.name()));
    }
    if let Some(weather) = scenario.weather {
        ctx.playtest_weather = Some(weather);
        notes.push(match weather {
            Some(kind) => format!("Drives start under forced {}.", kind.value()),
            None => "Drives start under a free sky.".to_string(),
        });
    }
    if let Some(abs) = scenario.abs {
        ctx.playtest_abs = Some(abs);
        notes.push(format!("Drives start with ABS {}.", abs.label()));
    }
    if let Some(traction) = scenario.drive_traction {
        ctx.playtest_drive_traction = Some(traction);
        notes.push(format!(
            "Drives start with drive traction {}.",
            traction.label()
        ));
    }
    if let Some(climb) = scenario.climb {
        ctx.playtest_climb = Some(climb);
        notes.push(format!("Drives start with climb {}.", climb.label()));
    }
    if let Some(sway) = scenario.trailer_sway {
        ctx.playtest_trailer_sway = Some(sway);
        notes.push(format!("Drives start with trailer sway {}.", sway.label()));
    }
    if let Some(glance) = scenario.mirror_glance {
        ctx.playtest_mirror_glance = Some(glance);
        notes.push(format!(
            "Drives start with mirror glance {}.",
            glance.label()
        ));
    }
    if let Some(pcc) = scenario.predictive_cruise {
        ctx.playtest_predictive_cruise = Some(pcc);
        notes.push(format!(
            "Drives start with predictive cruise {}.",
            pcc.key()
        ));
    }
    if let Some(alc) = scenario.assisted_lane_change {
        ctx.playtest_assisted_lane_change = Some(alc);
        notes.push(format!(
            "Drives start with assisted lane change {}.",
            alc.key()
        ));
    }
    if let Some(lk) = scenario.lane_keep_availability {
        ctx.playtest_lane_keep_availability = Some(lk);
        notes.push(format!(
            "Drives start with lane keep availability {}.",
            lk.key()
        ));
    }
    if let Some(jointed) = scenario.road_jointed {
        ctx.playtest_road_jointed = Some(jointed);
        notes.push(if jointed {
            "Drives keep a jointed road surface.".to_string()
        } else {
            "Drives keep a smooth road surface.".to_string()
        });
    }
    if let Some(seed) = scenario.board_seed {
        ctx.dispatch_board_seed = Some(seed);
        notes.push(format!("Dispatch board seed {seed}."));
    }
    if let Some(to) = &scenario.board_load_to {
        // A fresh board, so the cached one does not hide the added row.
        if let Some(p) = ctx.profile.as_mut() {
            p.dispatch_board_cache = None;
        }
        ctx.playtest_board_load_to = Some(to.clone());
        notes.push(format!("Dispatch boards add a load to {to}."));
    }
    if let Some(force) = scenario.force_tour_offer {
        ctx.playtest_force_tour_offer = force;
        if force {
            if let Some(p) = ctx.profile.as_mut() {
                p.dispatch_board_cache = None;
            }
            notes.push("Next dispatch board forces a planned two-load tour.".to_string());
        } else {
            notes.push("Dispatch board forced tour off.".to_string());
        }
    }
    if let Some(state) = scenario.planned_tour {
        use ff_core::models::jobs::tour::PlannedTourState;
        use ff_core::models::jobs::{job_from_payload, job_payload, JobBoard, OfferOptions};
        let mut msg = format!("Planned tour state {}.", state.as_str());
        if let Some(p) = ctx.profile.as_mut() {
            match state {
                PlannedTourState::Inactive => {
                    crate::states::city::held_load::clear_tour_continuation(p);
                    if let Some(trip) = p.active_trip.as_mut().and_then(Value::as_object_mut) {
                        if let Some(job_obj) = trip.get_mut("job").and_then(Value::as_object_mut) {
                            job_obj.remove("tour_next_leg");
                            job_obj.remove("tour_next");
                            job_obj.remove("tour_leg_number");
                        }
                    }
                }
                PlannedTourState::SecondLegWaiting => {
                    let here = world.resolve_city_key(&p.current_city);
                    let endorsements: Vec<&str> = p.career.endorsements().into_iter().collect();
                    let next_job = JobBoard::seeded(world, 7)
                        .offers(
                            &here,
                            &endorsements,
                            OfferOptions {
                                count: 5,
                                level: p.career.level(),
                                market: Some(&p.market),
                                carrier_key: Some(&p.carrier_key),
                                direct_freight: p.business_status
                                    == ff_core::models::business::INDEPENDENT_AUTHORITY,
                                lane_authority: Some(p.lane_authority()),
                                ..OfferOptions::default()
                            },
                        )
                        .into_iter()
                        .next();
                    if let Some(mut leg2) = next_job {
                        ff_core::models::jobs::normalize_job_cities(&mut leg2, world);
                        p.dispatch_board_cache = None;
                        crate::states::city::held_load::stage_tour_continuation(p, world, &leg2);
                        msg = format!(
                            "Planned tour second_leg_waiting: leg 2 to {} waiting on board.",
                            leg2.spoken_destination()
                        );
                    }
                }
                PlannedTourState::FirstLegActive | PlannedTourState::SecondLegActive => {
                    crate::states::city::held_load::clear_tour_continuation(p);
                    let level = p.career.level();
                    let market = p.market.clone();
                    let carrier_key = p.carrier_key.clone();
                    let lane_authority = p.lane_authority();
                    let endorsements: Vec<String> = p
                        .career
                        .endorsements()
                        .into_iter()
                        .map(str::to_string)
                        .collect();
                    let endorsement_refs: Vec<&str> =
                        endorsements.iter().map(String::as_str).collect();
                    if let Some(trip) = p.active_trip.as_mut().and_then(Value::as_object_mut) {
                        let maybe_job = trip
                            .get("job")
                            .and_then(Value::as_object)
                            .and_then(job_from_payload);
                        if let Some(mut job) = maybe_job {
                            ff_core::models::jobs::normalize_job_cities(&mut job, world);
                            state.write_job(&mut job);
                            if state == PlannedTourState::FirstLegActive
                                && job.tour_next_leg.is_none()
                            {
                                let dest = world.resolve_city_key(&job.destination);
                                let leg2 = JobBoard::seeded(world, 7)
                                    .offers(
                                        &dest,
                                        &endorsement_refs,
                                        OfferOptions {
                                            count: 3,
                                            level,
                                            market: Some(&market),
                                            carrier_key: Some(&carrier_key),
                                            lane_authority: Some(lane_authority),
                                            ..OfferOptions::default()
                                        },
                                    )
                                    .into_iter()
                                    .next()
                                    .map(|mut next| {
                                        ff_core::models::jobs::normalize_job_cities(
                                            &mut next, world,
                                        );
                                        next
                                    });
                                job.tour_next_leg = leg2.map(Box::new);
                            }
                            trip.insert("job".into(), Value::Object(job_payload(&job)));
                        }
                    }
                }
            }
        }
        notes.push(msg);
    }
    if let Some(goal_raw) = &scenario.destination_goal {
        use ff_core::models::destination_goal::{DestinationGoalEvent, DestinationGoalState};
        let lower = goal_raw.to_ascii_lowercase();
        let next_goal = if lower == "none" {
            DestinationGoalState::None
        } else if let Some(raw_city) = lower
            .strip_prefix("working_toward:")
            .map(|_| goal_raw["working_toward:".len()..].trim())
        {
            let resolved = resolve_city_forgiving(world, raw_city);
            if !world.cities.contains_key(&resolved) {
                return Err(format!("no city called {raw_city}"));
            }
            DestinationGoalState::WorkingToward { city: resolved }
        } else if let Some(raw_city) = lower
            .strip_prefix("arrived:")
            .map(|_| goal_raw["arrived:".len()..].trim())
        {
            let resolved = resolve_city_forgiving(world, raw_city);
            if !world.cities.contains_key(&resolved) {
                return Err(format!("no city called {raw_city}"));
            }
            DestinationGoalState::Arrived { city: resolved }
        } else {
            let resolved = resolve_city_forgiving(world, goal_raw);
            if !world.cities.contains_key(&resolved) {
                return Err(format!("no city called {goal_raw}"));
            }
            let here = ctx
                .profile
                .as_ref()
                .map(|p| world.resolve_city_key(&p.current_city))
                .unwrap_or_default();
            DestinationGoalState::None.next(DestinationGoalEvent::SetGoal {
                city: resolved,
                current_city: here,
            })
        };
        let status = next_goal.status_value();
        if let Some(p) = ctx.profile.as_mut() {
            p.hos.destination_goal = next_goal;
            p.dispatch_board_cache = None;
        }
        notes.push(format!("Destination request staged: {status}."));
    }
    if let Some(state) = scenario.personal_travel {
        if let Some(p) = ctx.profile.as_mut() {
            p.hos.personal_travel = state;
        }
        notes.push(format!("Personal travel state: {}.", state.key()));
    }
    if let Some(on) = scenario.tilt_steering {
        ctx.settings.touch_tilt_steering = on;
        notes.push(format!("Tilt steering {}.", if on { "on" } else { "off" }));
    }
    for (name, value) in &scenario.settings {
        if !ctx.settings.set_field(name, value) {
            return Err(format!(
                "no setting called {name}, or {value} is not a value it takes"
            ));
        }
        notes.push(format!("Setting {name} is now {value}."));
    }
    // A moved key, button or gesture takes effect at once, as it does when
    // the player moves one in Settings.
    if scenario.settings.keys().any(|name| {
        matches!(
            name.as_str(),
            "key_bindings" | "pad_bindings" | "touch_bindings" | "touch_menu_bindings"
        )
    }) {
        ctx.apply_bindings();
    }
    if let Some(paper) = &scenario.newspaper {
        match paper {
            Some(path) => {
                let issue = crate::newspaper::issue_from_file(std::path::Path::new(path))?;
                notes.push(format!("The game holds newspaper issue {}.", issue.issue));
                ctx.services.newspaper.stage(Some(issue));
            }
            None => {
                ctx.services.newspaper.stage(None);
                notes.push("The game holds no newspaper.".to_string());
            }
        }
    }
    let mut packs: Vec<(ff_core::radio_packs::RadioPack, String)> = Vec::new();
    if let Some(pack) = &scenario.rap_pack {
        let value = pack.clone().unwrap_or_else(|| "absent".to_string());
        packs.push((ff_core::radio_packs::RadioPack::Rap, value));
    }
    if scenario.radio_packs_notice {
        ctx.settings.radio_packs_notice_seen = false;
        packs.extend(
            ff_core::radio_packs::RadioPack::ALL
                .into_iter()
                .filter(|pack| *pack != ff_core::radio_packs::RadioPack::Rap)
                .map(|pack| (pack, "absent".to_string())),
        );
        notes.push("The message at start is owed.".to_string());
    }
    packs.extend(scenario.radio_packs.iter().cloned());
    if !packs.is_empty() {
        let service = ctx.services.radio_packs.clone();
        for (pack, value) in &packs {
            let staged = match value.as_str() {
                "absent" | "none" => service.stage(*pack, None),
                "installed" => service.stage_installed(*pack),
                path => service.stage(*pack, Some(std::path::Path::new(path))),
            };
            staged.map_err(|e| format!("could not stage the {} pack: {e}", pack.slug()))?;
        }
        service.poll();
        service.save_choices(&mut ctx.settings);
        notes.push(format!("Radio packs: {}.", service.status()));
    }
    ctx.save_profile();
    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_staged_date_lands_on_that_calendar_day() {
        for (date, spoken) in [
            ((5, 1), "May 1"),
            ((3, 21), "March 21"),
            ((1, 1), "January 1"),
        ] {
            assert_eq!(
                ff_core::sim::season::date_text(date_game_hours(date) + 9.0),
                spoken
            );
        }
        assert_eq!(parse_date("05-01"), Ok((5, 1)));
    }

    #[test]
    fn test_arguments_are_checked_before_anything_moves() {
        let bad = |json: &str| {
            let args: Map<String, Value> = serde_json::from_str(json).unwrap();
            Scenario::from_json(&args).expect_err("refused")
        };
        assert!(bad(r#"{"hour": 24}"#).contains("hour"));
        assert!(bad(r#"{"level": 0}"#).contains("level"));
        assert!(bad(r#"{"fuel_pct": 120}"#).contains("fuel_pct"));
        assert!(bad(r#"{"fatigue": -1}"#).contains("fatigue"));
        assert!(bad(r#"{"hos_since_break_min": -1}"#).contains("hos_since_break_min"));
        assert!(bad(r#"{"business": "owner"}"#).contains("business"));
        assert!(bad(r#"{"business_stage": "leased"}"#).contains("business_stage"));
        assert!(bad(r#"{"owned_trucks": ["spaceship"]}"#).contains("unknown truck"));
        assert!(bad(r#"{"endorsements": ["rocket"]}"#).contains("unknown endorsement"));
        assert!(bad(r#"{"settings": 3}"#).contains("settings"));
        assert!(bad(r#"{"date": "02-29"}"#).contains("date"));
        assert!(bad(r#"{"date": "May 1"}"#).contains("date"));
        let args: Map<String, Value> = serde_json::from_str(
            r#"{"city": "Tonopah", "level": 5, "business": "leased", "endorsements": ["hazmat"],
                "hour": 6.5, "fuel_pct": 25, "rested": true, "fatigue": 64,
                "settings": {"real_traffic": true}}"#,
        )
        .unwrap();
        let scenario = Scenario::from_json(&args).unwrap();
        assert_eq!(scenario.city.as_deref(), Some("Tonopah"));
        assert_eq!(scenario.level, Some(5));
        assert_eq!(scenario.business, Some(BusinessStage::LeasedOn));
        assert_eq!(scenario.endorsements, Some(vec!["hazmat".to_string()]));
        assert!(bad(r#"{"abs": "pulsing"}"#).contains("abs"));
        assert!(bad(r#"{"drive_traction": "slip"}"#).contains("drive_traction"));
        assert!(bad(r#"{"trailer_sway": "jackknife"}"#).contains("trailer_sway"));
        assert!(bad(r#"{"mirror_glance": "rear"}"#).contains("mirror_glance"));
        assert!(bad(r#"{"predictive_cruise": "coasting"}"#).contains("predictive_cruise"));
        assert!(bad(r#"{"assisted_lane_change": "swerving"}"#).contains("assisted_lane_change"));
        assert!(bad(r#"{"lane_keep_availability": "broken"}"#).contains("lane_keep_availability"));
        assert!(bad(r#"{"wipers": "turbo"}"#).contains("wipers"));
        assert!(bad(r#"{"fan": "turbo"}"#).contains("fan"));
        assert!(bad(r#"{"climate_mode": "defrost"}"#).contains("climate_mode"));
        assert!(bad(r#"{"glass": "frosted"}"#).contains("glass"));
        assert!(bad(r#"{"clarity": -0.1}"#).contains("clarity"));
        assert!(bad(r#"{"clarity": 1.1}"#).contains("clarity"));
        assert!(bad(r#"{"glass_issue": "icy"}"#).contains("glass_issue"));
        assert!(bad(r#"{"frost": -0.1}"#).contains("frost"));
        assert!(bad(r#"{"frost": 1.1}"#).contains("frost"));
        assert!(bad(r#"{"fog": -0.1}"#).contains("fog"));
        assert!(bad(r#"{"fog": 1.1}"#).contains("fog"));
        let args: Map<String, Value> = serde_json::from_str(
            r#"{"abs": "modulating", "drive_traction": "spinning",
                "trailer_sway": "off_tracking", "mirror_glance": "left",
                "predictive_cruise": "jake_anticipating",
                "assisted_lane_change": "waiting_for_gap_left",
                "lane_keep_availability": "dropped_out_snow",
                "wipers": "high",
                "fan": "medium",
                "climate_mode": "heat",
                "glass": "hazy",
                "clarity": 0.42,
                "glass_issue": "frosting",
                "frost": 0.65,
                "fog": 0.15}"#,
        )
        .unwrap();
        let staged = Scenario::from_json(&args).unwrap();
        assert_eq!(staged.wipers, Some(ff_core::sim::cab::Wipers::High));
        assert_eq!(staged.fan, Some(ff_core::sim::cab::FanSpeed::Medium));
        assert_eq!(
            staged.climate_mode,
            Some(ff_core::sim::cab::ClimateMode::Heat)
        );
        assert_eq!(staged.glass, Some(ff_core::sim::cab::Glass::Hazy));
        assert_eq!(staged.clarity, Some(0.42));
        assert_eq!(
            staged.glass_issue,
            Some(ff_core::sim::cab::GlassIssue::Frosting)
        );
        assert_eq!(staged.frost, Some(0.65));
        assert_eq!(staged.fog, Some(0.15));
        assert_eq!(
            staged.predictive_cruise,
            Some(
                ff_core::sim::predictive_cruise::PredictiveCruiseState::JakeAnticipating {
                    target_stage: 1,
                }
            )
        );
        assert_eq!(
            staged.assisted_lane_change,
            Some(
                ff_core::sim::lane_change_assist::AssistedLaneChange::WaitingForGap {
                    target_lane: 1,
                    side: ff_core::sim::lane_change_assist::BlindSpotSide::Left,
                    waited_s: 0.0,
                }
            )
        );
        assert_eq!(
            staged.lane_keep_availability,
            Some(
                ff_core::sim::lane_keep_status::LaneKeepAvailability::DroppedOut {
                    reason: ff_core::sim::lane_keep_status::LaneKeepDropoutReason::SnowCovered,
                }
            )
        );
        assert_eq!(
            staged.abs,
            Some(ff_core::sim::vehicle::AbsState::Modulating { phase_s: 0.0 })
        );
        assert_eq!(
            staged.drive_traction,
            Some(ff_core::sim::vehicle::DriveTractionState::Spinning)
        );
        assert_eq!(
            staged.trailer_sway,
            Some(ff_core::sim::vehicle::TrailerSwayState::OffTracking)
        );
        assert_eq!(
            staged.mirror_glance,
            Some(ff_core::sim::mirror_glance::MirrorGlance::Left {
                remaining_s: ff_core::sim::mirror_glance::MIRROR_GLANCE_DURATION_S,
            })
        );
        assert!(scenario.rested);
        assert_eq!(scenario.fatigue, Some(64.0));
        assert_eq!(
            scenario.settings.get("real_traffic"),
            Some(&Value::Bool(true))
        );
        assert!(bad(r#"{"safe_parking_grace": "unknown"}"#).contains("safe_parking_grace"));
        let grace_args: Map<String, Value> =
            serde_json::from_str(r#"{"safe_parking_grace": "active"}"#).unwrap();
        let grace = Scenario::from_json(&grace_args).unwrap();
        assert_eq!(
            grace.safe_parking_grace,
            Some(ff_core::sim::hos::SafeParkingGrace::Active)
        );
        assert!(bad(r#"{"planned_tour": "bogus"}"#).contains("planned_tour"));
        let tour_args: Map<String, Value> = serde_json::from_str(
            r#"{"force_tour_offer": true, "planned_tour": "second_leg_waiting"}"#,
        )
        .unwrap();
        let tour = Scenario::from_json(&tour_args).unwrap();
        assert_eq!(tour.force_tour_offer, Some(true));
        assert_eq!(
            tour.planned_tour,
            Some(ff_core::models::jobs::tour::PlannedTourState::SecondLegWaiting)
        );

        assert!(bad(r#"{"personal_travel": "bogus"}"#).contains("personal_travel"));
        assert!(bad(r#"{"destination_goal": "working_toward:   "}"#).contains("destination_goal"));
        assert!(bad(r#"{"destination_goal": "arrived:"}"#).contains("destination_goal"));
        let travel_args: Map<String, Value> = serde_json::from_str(
            r#"{"city": "Denver", "destination_goal": "working_toward:Phoenix", "personal_travel": "rest_required_before_dispatch"}"#,
        )
        .unwrap();
        let travel = Scenario::from_json(&travel_args).unwrap();
        assert_eq!(
            travel.destination_goal.as_deref(),
            Some("working_toward:Phoenix")
        );
        assert_eq!(
            travel.personal_travel,
            Some(ff_core::sim::hos::PersonalTravelState::RestRequiredBeforeDispatch)
        );
        let clear_args: Map<String, Value> =
            serde_json::from_str(r#"{"destination_goal": "none", "personal_travel": "inactive"}"#)
                .unwrap();
        let clear = Scenario::from_json(&clear_args).unwrap();
        assert_eq!(clear.destination_goal.as_deref(), Some("none"));
        assert_eq!(
            clear.personal_travel,
            Some(ff_core::sim::hos::PersonalTravelState::Inactive)
        );
        assert!(Scenario::from_json(&Map::new()).unwrap().is_empty());
    }
}
