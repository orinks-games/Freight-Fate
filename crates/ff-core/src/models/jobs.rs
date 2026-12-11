//! Cargo catalog and job generation (port of `freight_fate/models/jobs.py`).
//!
//! Jobs are generated at a city's freight locations, pay by real route miles,
//! and gate special cargo behind license endorsements earned through the
//! career system.

use serde_json::{json, Map, Value};

use crate::data::world::World;
use crate::data::world_constants::{lookup, LOCATION_TYPE_LABELS};
use crate::data::world_models::CrossingLoad;
use crate::models::border_freight::load_card_line;
use crate::models::career::JobView;
use crate::models::save_migration::json_f64;
use crate::models::start_options::pay_plan_for_key;
use crate::models::trailers::{required_program_text, trailer_keys_for_cargo};
use crate::pyfmt::{fmt_f, fmt_grouped, py_str_float, round_py_n};
use crate::speech_text::{the_city, typed_name};

mod board;
#[cfg(test)]
mod board_draw_tests;
#[cfg(test)]
mod cattle_sweep_tests;
pub mod cross_border;
#[cfg(test)]
mod cross_border_tests;
mod deadline;
pub mod ferry_lane;
pub mod hazmat;
pub mod hos_stops;
#[cfg(test)]
mod own_authority_board_tests;
mod posted_route;
pub mod relay;
#[cfg(test)]
mod team_tests;
#[cfg(test)]
mod tests;
pub mod tour;
mod urgency;
#[cfg(test)]
mod urgency_tests;

pub use board::{
    city_heading_progress, reachable_cities, reachable_cities_for, reachable_cities_with,
    turn_angle_deg, Candidate, JobBoard, OfferOptions,
};
pub use deadline::{
    curve_ceilings, departure_deadline_hours, dispatch_deadline_hours,
    dispatch_deadline_hours_for_mode, fair_active_deadline, minimum_pay_for_level, plan_hos,
    plan_hos_for_mode, remaining_route_hos_plan, required_hours, route_drive_hours,
    route_drive_hours_over, route_planning_limit, route_required_hours, segment_hours,
    start_counts, team_deadline_hours, team_required_hours, CurveBand, HosPlan,
    ACTIVE_TRIP_FAIRNESS_SLACK, DEADLINE_AVG_MPH, DEADLINE_DISPATCH_MIN_SLACK_H,
    DEADLINE_DISPATCH_SLACK_RANGE, DEADLINE_MIN_SEGMENT_MPH, DEADLINE_PLANNING_SPEED_FACTOR,
    DEADLINE_SAMPLE_MI, DISPATCH_FLAT_MINIMUM_BY_LEVEL, HOOKUP_FEE,
    LONG_HAUL_MINIMUM_RATE_BY_LEVEL, SHORT_HAUL_FULL_PREMIUM_MI, SHORT_HAUL_RATE_BY_LEVEL,
    SHORT_HAUL_TAPER_END_RATE_BY_LEVEL,
};
pub use posted_route::posted_route;

pub use urgency::{
    LoadUrgency, FLEXIBLE_LOAD_PAY_MULT, FLEXIBLE_LOAD_SHARE, FLEXIBLE_LOAD_SLACK_RANGE,
    HOT_LOAD_PAY_MULT, HOT_LOAD_SHARE, HOT_LOAD_SLACK, STANDARD_LOAD_SLACK_RANGE,
};

mod catalog;
pub use catalog::{
    cargo_type, credentials_clause, credentials_clause_in, endorsement_label, facility_cargo,
    facility_cargo_table, market_tag_cargo_bonus, CargoType, CARGO_CATALOG,
    FACILITY_SELECTION_WEIGHTS, MARKET_TAG_CARGO_BONUS,
};

pub fn facility_label(location_type: &str) -> String {
    lookup(LOCATION_TYPE_LABELS, location_type)
        .map(str::to_string)
        .unwrap_or_else(|| location_type.replace('_', " "))
}

pub fn facility_text(
    location_type: &str,
    location_name: &str,
    city: &str,
    locality: &str,
) -> String {
    if location_type == "metro_market" || is_legacy_facility_name(city, location_name) {
        return format!("{} metro freight market", the_city(city));
    }
    let place = if !locality.is_empty() && !location_name.contains(locality) {
        format!(" near {locality}")
    } else {
        String::new()
    };
    // Drop the type prefix when the proper name already carries it, so
    // "cross-dock Chicago Cross-Dock in Chicago" is not the type twice
    // (research doc R6).
    format!(
        "{}{place} in {city}",
        typed_name(&facility_label(location_type), location_name, " ")
    )
}

pub fn facility_offer_text(
    location_type: &str,
    location_name: &str,
    city: &str,
    locality: &str,
) -> String {
    if location_type == "metro_market" || is_legacy_facility_name(city, location_name) {
        return format!("{} metro freight market", the_city(city));
    }
    let place = if !locality.is_empty() && !location_name.contains(locality) {
        format!(" near {locality}")
    } else {
        String::new()
    };
    format!("{location_name}{place} in {city}")
}

/// Ice cream and frozen-food docks still use the single chilled setpoint, so the
/// spoken cargo label says chilled rather than frozen. The facility name itself
/// is never rewritten.
pub fn facility_ships_frozen_as_chilled(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("ice cream")
        || n.contains("frozen food")
        || n.contains("frozen foods")
        || n.contains("fresh frozen")
        || (n.contains("frozen") && (n.contains("warehouse") || n.contains("distribution")))
}

fn is_legacy_facility_name(city: &str, location_name: &str) -> bool {
    let normalized = location_name.trim().to_lowercase();
    let city_lower = city.to_lowercase();
    normalized.is_empty()
        || normalized == city_lower
        || normalized == format!("{city_lower} freight market")
        || normalized == format!("{city_lower} metro freight market")
}

/// A dispatched (or offered) load.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub cargo: &'static CargoType,
    pub weight_tons: f64,
    /// city key; legacy saves hold the old display name
    pub origin: String,
    pub origin_location: String,
    /// city key; legacy saves hold the old display name
    pub destination: String,
    /// shortest-route miles, used for pay and deadline
    pub distance_mi: f64,
    /// The miles of the road dispatch sent the truck, when longer than
    /// the posted `distance_mi`; 0 when it is the posted road. Paid and
    /// credited at settlement. `distance_mi` stays the posted figure, which
    /// the shipper's yard and dock draws are seeded from.
    pub dispatched_mi: f64,
    pub pay: f64,
    /// Empty-leg pay already included in a relayed load's posted pay.
    pub(crate) relay_deadhead_pay: f64,
    pub deadline_game_h: f64,
    /// market multiplier already applied to pay
    pub market_mult: f64,
    pub origin_type: String,
    pub destination_location: String,
    pub destination_type: String,
    pub origin_facility_id: String,
    pub destination_facility_id: String,
    pub origin_locality: String,
    pub destination_locality: String,
    /// empty reposition run: relocate, no cargo or pay
    pub bobtail: bool,
    // A carrier-ASSIGNED reposition (dispatch sent you empty to a nearby city)
    // rather than a driver-chosen bobtail (self-serve, owner-operators only).
    // Always False when bobtail is False. Distinguishes the settlement and
    // abandon-penalty rules: an assigned reposition still pays a reduced
    // empty-mile rate and still earns mileage XP, and walking away from it
    // costs reputation, not the flat dollar penalty a real load carries.
    pub assigned: bool,
    // Speakable city names, set at dispatch. Legacy payloads predate these
    // fields, but there origin/destination hold the old spoken display name,
    // so the fallback properties below always read cleanly.
    pub origin_spoken: String,
    pub destination_spoken: String,
    // The deadline was stretched to cover a 10-hour rest the driver's
    // CURRENT shift clock will force mid-run (a fresh clock would not
    // have needed one). Spoken so the long number reads as the law, not
    // dispatcher generosity.
    pub deadline_covers_rest: bool,
    /// That rest is the 8-hour Canadian night: the route stays in Canada
    /// (`HosPlan::eight_hour_nights`).
    pub deadline_rest_canadian: bool,
    /// The deadline also budgets a 34-hour (or 36-hour in Canada) weekly cycle
    /// restart under realistic HOS.
    pub deadline_covers_restart: bool,
    /// A team load: booked for a driver and a co-driver taking turns, so its
    /// deadline allows no 10-hour break and it pays more.
    pub team: bool,
    pub seasonal_weight_limit: Option<SeasonalWeightLimit>,
    /// The placarded material, for placarded cargo; None for an old save
    /// whose packaged load never named one.
    pub hazmat: Option<&'static hazmat::HazmatCommodity>,
    /// How fast the shipper needs it: a hot load pays more on a tight
    /// deadline, a flexible delivery less on a wide one.
    pub urgency: LoadUrgency,
    /// A load that rides a ferry: its crossing, fare and passage.
    pub ferry: Option<ferry_lane::FerryLoad>,
    /// Regional directional lane rate multiplier already applied to pay (`1.0` when neutral/untracked).
    pub lane_rate_mult: f64,
    /// Career clock hour (`profile.game_hours`) when the freight is ready to load, or `None` when ready now.
    pub ready_at_game_h: Option<f64>,
    /// Optional follow-on leg for a planned two-load tour, waiting at the destination city.
    pub tour_next_leg: Option<Box<Job>>,
    /// Tour leg indicator: `0` = standalone, `1` = accepted leg 1 of a tour, `2` = leg 2 of a tour.
    pub tour_leg_number: u8,
    /// Off-duty owner-operator personal road trip: zero deadline, zero hours-of-service burn.
    pub personal_road_trip: bool,
}

/// Seasonal weight restriction recorded when a job is dispatched.
#[derive(Debug, Clone, PartialEq)]
pub struct SeasonalWeightLimit {
    pub highway: String,
    pub percent: u8,
}

/// The keyword arguments of `Job.describe`, each with its Python default.
#[derive(Debug, Clone, Default)]
pub struct DescribeOptions<'a> {
    pub index: Option<usize>,
    pub total: Option<usize>,
    pub trailer_note: &'a str,
    pub display_pay: Option<f64>,
    /// After "Pays N dollars, ": what the driver keeps, such as
    /// "about 247 to you".
    pub pay_preview: &'a str,
    pub distance_text: &'a str,
    /// The empty drive to a pickup in another city, such as "40 miles".
    pub empty_first: &'a str,
    /// Any closing sentences, such as a weight warning.
    pub extra: &'a str,
    /// Say the load's weight in metric tonnes, for a player whose readouts
    /// are in kilometers; US tons otherwise.
    pub metric: bool,
    /// The career's licence and training words, for the credentials a load
    /// requires.
    pub words: crate::models::country_words::CountryWords,
}

/// "Buffalo to Jamestown, New York", naming the state once when both
/// cities share it.
/// The origin as a route names it: the city alone when the destination is
/// in the same state, which the destination then says.
pub fn route_origin<'a>(origin: &'a str, destination: &str) -> &'a str {
    let state = |place: &str| place.rsplit_once(", ").map(|(_, s)| s.to_string());
    match (origin.rsplit_once(", "), state(destination)) {
        (Some((city, from_state)), Some(to_state)) if from_state == to_state => city,
        _ => origin,
    }
}

impl Job {
    /// The load as a tunnel or bridge judges it, on a stock rig.
    pub fn crossing_load(&self) -> CrossingLoad {
        if self.bobtail {
            return CrossingLoad::standard_rig(false);
        }
        let cargo_lb = (self.weight_tons * 2000.0).round().max(0.0) as u32;
        CrossingLoad::standard_rig(true)
            .with_cargo(self.cargo.key, self.cargo.tank, cargo_lb)
            .with_hazard_class(self.hazmat.map(|h| h.class))
    }

    /// `Job(cargo, weight_tons, origin, origin_location, destination,
    /// distance_mi, pay, deadline_game_h)` with every other field at its
    /// default.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        cargo: &'static CargoType,
        weight_tons: f64,
        origin: &str,
        origin_location: &str,
        destination: &str,
        distance_mi: f64,
        pay: f64,
        deadline_game_h: f64,
    ) -> Self {
        Job {
            cargo,
            weight_tons,
            origin: origin.to_string(),
            origin_location: origin_location.to_string(),
            destination: destination.to_string(),
            distance_mi,
            dispatched_mi: 0.0,
            pay,
            relay_deadhead_pay: 0.0,
            deadline_game_h,
            market_mult: 1.0,
            origin_type: "terminal".to_string(),
            destination_location: String::new(),
            destination_type: "terminal".to_string(),
            origin_facility_id: String::new(),
            destination_facility_id: String::new(),
            origin_locality: String::new(),
            destination_locality: String::new(),
            bobtail: false,
            assigned: false,
            origin_spoken: String::new(),
            destination_spoken: String::new(),
            deadline_covers_rest: false,
            deadline_rest_canadian: false,
            deadline_covers_restart: false,
            seasonal_weight_limit: None,
            team: false,
            hazmat: hazmat::default_commodity(cargo.key),
            urgency: LoadUrgency::Standard,
            ferry: None,
            lane_rate_mult: 1.0,
            ready_at_game_h: None,
            tour_next_leg: None,
            tour_leg_number: 0,
            personal_road_trip: false,
        }
    }

    /// Hours remaining until this pickup is ready (`0.0` when ready now).
    pub fn pickup_wait_h(&self, now_game_h: f64) -> f64 {
        self.ready_at_game_h
            .map_or(0.0, |ready| (ready - now_game_h).max(0.0))
    }

    /// Dispatch sent the truck a longer road than the board posted, for
    /// construction or weather the board could not see. The carrier pays
    /// the miles it sends: pay scales with them, the deadline gains the
    /// extra driving time, and the settlement credits the miles driven.
    /// True when anything changed. A shorter road keeps the posted pay.
    pub fn rerate_for_dispatched_miles(&mut self, miles: f64, extra_drive_h: f64) -> bool {
        let miles = round_py_n(miles, 1);
        if self.bobtail || self.distance_mi <= 0.0 || miles <= self.credited_mi() + 0.5 {
            return false;
        }
        self.pay = round_py_n(self.pay * miles / self.credited_mi(), 2);
        self.deadline_game_h = round_py_n(self.deadline_game_h + extra_drive_h.max(0.0), 1);
        self.dispatched_mi = miles;
        true
    }

    /// The miles paid and credited: the road dispatch sent, else the posted.
    pub fn credited_mi(&self) -> f64 {
        if self.dispatched_mi > 0.0 {
            self.dispatched_mi
        } else {
            self.distance_mi
        }
    }

    /// "29 head of fed cattle" for a live cattle load; None for any other.
    pub fn cattle_head_text(&self) -> Option<String> {
        if self.cargo.key != crate::sim::livestock::LIVESTOCK_CARGO_KEY {
            return None;
        }
        let kind = crate::sim::livestock::CattleKind::for_origin(&self.origin_type);
        Some(crate::sim::livestock::head_text(
            kind.head_for_tons(self.weight_tons),
            kind,
        ))
    }

    pub fn spoken_origin(&self) -> &str {
        if self.origin_spoken.is_empty() {
            &self.origin
        } else {
            &self.origin_spoken
        }
    }

    pub fn spoken_destination(&self) -> &str {
        if self.destination_spoken.is_empty() {
            &self.destination
        } else {
            &self.destination_spoken
        }
    }

    /// `job.describe()` with every keyword at its default.
    pub fn describe_plain(&self) -> String {
        self.describe(&DescribeOptions::default())
    }

    /// `job.describe(index, total)`.
    pub fn describe_numbered(&self, index: usize, total: usize) -> String {
        self.describe(&DescribeOptions {
            index: Some(index),
            total: Some(total),
            ..DescribeOptions::default()
        })
    }

    /// The board line: only what decides whether to take the load. The
    /// facilities, equipment and market are on the job details screen.
    pub fn describe(&self, opts: &DescribeOptions<'_>) -> String {
        let prefix = match opts.index {
            Some(index) => format!(
                "Job {index} of {}: ",
                opts.total
                    .map(|t| t.to_string())
                    .unwrap_or_else(|| "None".to_string())
            ),
            None => String::new(),
        };
        let endorsement = if self.cargo.credentials.is_empty() {
            String::new()
        } else {
            let credentials_clause = credentials_clause_in(self.cargo.credentials, opts.words);
            format!(" Requires {credentials_clause}.")
        };
        // Whole sentences, so a catalog has each one with its words.
        let tons = fmt_f(self.weight_tons, 0);
        let tonnes = fmt_f(self.weight_tons * 0.90718474, 0);
        let cargo = self.spoken_cargo_label();
        let destination = self.spoken_destination();
        let origin = route_origin(self.spoken_origin(), destination);
        // A load for a border transfer yard names its Mexican consignee;
        // the yard in the US city is still where the trailer is delivered.
        let load = match load_card_line(self, destination) {
            Some(card) if opts.metric => {
                format!("{tonnes} tonnes of {cargo} from {origin} {card}.")
            }
            None if opts.metric => {
                format!("{tonnes} tonnes of {cargo} from {origin} to {destination}.")
            }
            Some(card) => format!("{tons} tons of {cargo} from {origin} {card}."),
            None => format!("{tons} tons of {cargo} from {origin} to {destination}."),
        };
        // Live cattle: how many head. The 28-hour limit is on the load's
        // details, in the status and in Check the cattle.
        let cattle = match self.cattle_head_text() {
            Some(head) => format!(" {head}."),
            None => String::new(),
        };
        let trailer = if opts.trailer_note.is_empty() {
            String::new()
        } else {
            format!(" {}", opts.trailer_note)
        };
        let seasonal_weight = match self.seasonal_weight_limit.as_ref() {
            Some(limit) => format!(
                " Spring weight limits on the {}: axle loads held to {} percent of the legal limit.",
                limit.highway, limit.percent
            ),
            None => String::new(),
        };
        let empty_first = if opts.empty_first.is_empty() {
            String::new()
        } else {
            let miles = opts.empty_first;
            format!(" {miles} empty to the pickup first.")
        };
        let pay = fmt_grouped(opts.display_pay.unwrap_or(self.pay), 0);
        let pay_text = if opts.pay_preview.is_empty() {
            format!("Pays {pay} dollars.")
        } else {
            format!("Pays {pay} dollars, {}.", opts.pay_preview)
        };
        let distance = if opts.distance_text.is_empty() {
            format!("{} miles", fmt_f(self.distance_mi, 0))
        } else {
            opts.distance_text.to_string()
        };
        let hours = fmt_f(self.deadline_game_h, 0);
        let terms = if self.deadline_covers_rest && !self.team && self.deadline_rest_canadian {
            format!("{distance}, deadline {hours} hours with an 8-hour rest.")
        } else if self.deadline_covers_rest && !self.team {
            format!("{distance}, deadline {hours} hours with a 10-hour rest.")
        } else {
            format!("{distance}, deadline {hours} hours.")
        };
        let team = if self.team {
            "Team load: you and a co-driver take turns at the wheel."
        } else {
            ""
        };
        // The urgency sits between the deadline and the team sentence.
        let deadline = [terms.as_str(), self.urgency.board_sentence(), team]
            .into_iter()
            .filter(|sentence| !sentence.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let extra = if opts.extra.is_empty() {
            String::new()
        } else {
            format!(" {}", opts.extra)
        };
        format!(
            "{prefix}{load}{cattle} {deadline}{empty_first} {pay_text}{trailer}{seasonal_weight}{endorsement}{extra}"
        )
    }

    pub fn origin_facility_text(&self) -> String {
        facility_text(
            &self.origin_type,
            &self.origin_location,
            self.spoken_origin(),
            &self.origin_locality,
        )
    }

    /// The pickup's own name, for a line spoken in its city: "Buffalo
    /// Grocery Distribution Center", or the metro market when it has none.
    pub fn origin_short_name(&self) -> String {
        let name = self.origin_location.trim();
        if self.origin_type == "metro_market" || is_legacy_facility_name(self.spoken_origin(), name)
        {
            return self.origin_offer_text();
        }
        name.to_string()
    }

    pub fn origin_offer_text(&self) -> String {
        facility_offer_text(
            &self.origin_type,
            &self.origin_location,
            self.spoken_origin(),
            &self.origin_locality,
        )
    }

    pub fn destination_facility_text(&self) -> String {
        facility_text(
            &self.destination_type,
            &self.destination_location,
            self.spoken_destination(),
            &self.destination_locality,
        )
    }

    pub fn destination_offer_text(&self) -> String {
        facility_offer_text(
            &self.destination_type,
            &self.destination_location,
            self.spoken_destination(),
            &self.destination_locality,
        )
    }

    /// Player-facing cargo name. Frozen-food docks keep their real facility
    /// names; the load is still labeled chilled at the v1 setpoint.
    pub fn spoken_cargo_label(&self) -> &'static str {
        let frozen_dock = facility_ships_frozen_as_chilled(&self.origin_location)
            || facility_ships_frozen_as_chilled(&self.destination_location);
        if frozen_dock && self.cargo.key == "food" {
            return "chilled food";
        }
        if frozen_dock && self.cargo.needs_reefer() {
            return "chilled goods";
        }
        self.cargo.label
    }

    pub fn equipment_text(&self) -> String {
        self.cargo.equipment_text()
    }

    /// `job.locked_reason(endorsements, level, trailer_programs=...,
    /// carrier_trailer_support=...)`; `""` when the job is open.
    pub fn locked_reason<S: AsRef<str>>(
        &self,
        endorsements: &[S],
        level: i64,
        trailer_programs: Option<&[S]>,
        carrier_trailer_support: bool,
    ) -> String {
        self.locked_reason_in(
            endorsements,
            level,
            trailer_programs,
            carrier_trailer_support,
            crate::models::country_words::CountryWords::Us,
        )
    }

    /// [`Job::locked_reason`] with missing credentials named in the
    /// career's words.
    pub fn locked_reason_in<S: AsRef<str>>(
        &self,
        endorsements: &[S],
        level: i64,
        trailer_programs: Option<&[S]>,
        carrier_trailer_support: bool,
        words: crate::models::country_words::CountryWords,
    ) -> String {
        if level < self.cargo.min_level {
            return format!("Level {} drivers unlock this cargo.", self.cargo.min_level);
        }
        let missing = self.cargo.missing_credentials(endorsements);
        if !missing.is_empty() {
            let credentials_clause = credentials_clause_in(&missing, words);
            return format!("Requires {credentials_clause}.");
        }
        if !carrier_trailer_support {
            if let Some(programs) = trailer_programs {
                let required = self.required_trailers();
                let supported = programs.iter().any(|p| required.contains(&p.as_ref()));
                if !supported {
                    return format!(
                        "Requires {} trailer program.",
                        required_program_text(self.cargo.key)
                    );
                }
            }
        }
        String::new()
    }

    pub fn required_trailers(&self) -> &'static [&'static str] {
        trailer_keys_for_cargo(self.cargo.key)
    }

    /// Final payment given delivery time and cargo condition.
    ///
    /// On-time pay works like real shipper scorecards: hitting the delivery
    /// window earns the full flat bonus, with no extra reward for racing in
    /// far ahead of the appointment. `on_time_bonus` defaults to 0.15.
    pub fn payout(&self, hours_taken: f64, damage_pct: f64, on_time_bonus: f64) -> f64 {
        // A ferry fare in the pay passes through to the ship: no bonus,
        // late cut or damage cut applies to it.
        let fare = self.ferry_fare_usd();
        let mut pay = (self.pay - fare).max(0.0);
        if hours_taken <= self.deadline_game_h {
            pay *= 1.0 + on_time_bonus;
        } else {
            let hours_late = hours_taken - self.deadline_game_h;
            pay *= (1.0 - 0.08 * hours_late).max(0.4);
        }
        if self.cargo.fragile {
            pay *= (1.0 - damage_pct / 100.0).max(0.5);
        } else {
            pay *= (1.0 - damage_pct / 200.0).max(0.7);
        }
        round_py_n(pay + fare, 2)
    }

    /// `job.payout(hours_taken, damage_pct)` with the default on-time bonus.
    pub fn payout_default(&self, hours_taken: f64, damage_pct: f64) -> f64 {
        self.payout(hours_taken, damage_pct, 0.15)
    }
}

impl JobView for Job {
    fn distance_mi(&self) -> f64 {
        self.distance_mi
    }
    fn weight_tons(&self) -> f64 {
        self.weight_tons
    }
    fn deadline_game_h(&self) -> f64 {
        self.deadline_game_h
    }
    fn cargo_key(&self) -> &str {
        self.cargo.key
    }
    fn origin_type(&self) -> &str {
        &self.origin_type
    }
    fn origin_facility_id(&self) -> &str {
        &self.origin_facility_id
    }
    fn origin_location(&self) -> &str {
        &self.origin_location
    }
    fn destination_type(&self) -> &str {
        &self.destination_type
    }
    fn destination_facility_id(&self) -> &str {
        &self.destination_facility_id
    }
    fn destination_location(&self) -> &str {
        &self.destination_location
    }
}

/// Python truthiness of a JSON value (`bool(value)`).
pub(crate) fn py_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// Python `str(value)` of a JSON scalar.
pub(crate) fn py_str(value: &Value) -> String {
    match value {
        Value::Null => "None".to_string(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "True" } else { "False" }.to_string(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() => py_str_float(f),
            _ => n.to_string(),
        },
        other => other.to_string(),
    }
}

/// `job_payload(job)`: the save snapshot of a job.
pub fn job_payload(job: &Job) -> Map<String, Value> {
    let value = json!({
        "cargo": job.cargo.key,
        "weight_tons": job.weight_tons,
        "origin": job.origin,
        "origin_location": job.origin_location,
        "origin_type": job.origin_type,
        "origin_facility_id": job.origin_facility_id,
        "origin_locality": job.origin_locality,
        "destination": job.destination,
        "destination_location": job.destination_location,
        "destination_type": job.destination_type,
        "destination_facility_id": job.destination_facility_id,
        "destination_locality": job.destination_locality,
        "origin_spoken": job.origin_spoken,
        "destination_spoken": job.destination_spoken,
        "distance_mi": job.distance_mi,
        "pay": job.pay,
        "deadline_game_h": job.deadline_game_h,
        "market_mult": job.market_mult,
        "bobtail": job.bobtail,
        "assigned": job.assigned,
        "deadline_covers_rest": job.deadline_covers_rest,
        "seasonal_weight_limit": job.seasonal_weight_limit.as_ref().map(|limit| {
            json!({
                "highway": limit.highway.as_str(),
                "percent": limit.percent,
            })
        }),
        "team": job.team,
        "urgency": job.urgency.key(),
    });
    match value {
        Value::Object(mut map) => {
            if let Some(material) = job.hazmat {
                map.insert("hazmat".into(), json!(material.key));
            }
            if job.dispatched_mi > 0.0 {
                map.insert("dispatched_mi".into(), json!(job.dispatched_mi));
            }
            if job.relay_deadhead_pay > 0.0 {
                map.insert("relay_deadhead_pay".into(), json!(job.relay_deadhead_pay));
            }
            if let Some(ferry) = &job.ferry {
                if let Ok(value) = serde_json::to_value(ferry) {
                    map.insert("ferry".into(), value);
                }
            }
            if (job.lane_rate_mult - 1.0).abs() > 1e-6 {
                map.insert("lane_rate_mult".into(), json!(job.lane_rate_mult));
            }
            if let Some(ready_at) = job.ready_at_game_h {
                map.insert("ready_at_game_h".into(), json!(ready_at));
            }
            if job.deadline_covers_restart {
                map.insert("deadline_covers_restart".into(), json!(true));
            }
            if job.deadline_rest_canadian {
                map.insert("deadline_rest_canadian".into(), json!(true));
            }
            if let Some(next) = &job.tour_next_leg {
                map.insert("tour_next_leg".into(), Value::Object(job_payload(next)));
            }
            if job.tour_leg_number != 0 {
                map.insert("tour_leg_number".into(), json!(job.tour_leg_number));
            }
            if job.personal_road_trip {
                map.insert("personal_road_trip".into(), json!(true));
            }
            map
        }
        _ => unreachable!("json! object"),
    }
}

fn str_or(data: &Map<String, Value>, key: &str, default: &str) -> String {
    match data.get(key) {
        None => default.to_string(),
        Some(v) => py_str(v),
    }
}

/// A field that is present and truthy (`data.get(key) or ...`), as `str()`.
fn truthy_str(data: &Map<String, Value>, key: &str) -> Option<String> {
    let value = data.get(key)?;
    if !py_truthy(value) {
        return None;
    }
    Some(py_str(value))
}

/// `job_from_payload(data)`: `None` where Python raised (`KeyError` on a
/// missing cargo / origin / destination / distance / pay / deadline).
pub fn job_from_payload(data: &Map<String, Value>) -> Option<Job> {
    let cargo = cargo_type(data.get("cargo")?.as_str()?)?;
    let origin = py_str(data.get("origin")?);
    let destination = py_str(data.get("destination")?);
    let origin_location = truthy_str(data, "origin_location")
        .or_else(|| truthy_str(data, "origin_facility"))
        .unwrap_or_else(|| {
            format!(
                "{} freight market",
                truthy_str(data, "origin_spoken").unwrap_or_else(|| origin.clone())
            )
        });
    let destination_location = truthy_str(data, "destination_location")
        .or_else(|| truthy_str(data, "destination_facility"))
        .unwrap_or_else(|| {
            format!(
                "{} freight market",
                truthy_str(data, "destination_spoken").unwrap_or_else(|| destination.clone())
            )
        });
    let number = |key: &str| -> Option<f64> {
        let v = data.get(key)?;
        let f = json_f64(Some(v), f64::NAN);
        (!f.is_nan()).then_some(f)
    };
    let mut job = Job::new(
        cargo,
        number("weight_tons")?,
        &origin,
        &origin_location,
        &destination,
        number("distance_mi")?,
        number("pay")?,
        number("deadline_game_h")?,
    );
    job.market_mult = json_f64(data.get("market_mult"), 1.0);
    job.lane_rate_mult = json_f64(data.get("lane_rate_mult"), 1.0);
    job.ready_at_game_h = data
        .get("ready_at_game_h")
        .and_then(Value::as_f64)
        .filter(|h| h.is_finite());
    job.dispatched_mi = json_f64(data.get("dispatched_mi"), 0.0).max(0.0);
    job.relay_deadhead_pay = json_f64(data.get("relay_deadhead_pay"), 0.0).max(0.0);
    job.origin_type = str_or(data, "origin_type", "metro_market");
    job.destination_location = destination_location;
    job.destination_type = str_or(data, "destination_type", "metro_market");
    job.origin_facility_id = str_or(data, "origin_facility_id", "");
    job.destination_facility_id = str_or(data, "destination_facility_id", "");
    job.origin_locality = str_or(data, "origin_locality", "");
    job.destination_locality = str_or(data, "destination_locality", "");
    job.bobtail = data.get("bobtail").is_some_and(py_truthy);
    job.assigned = data.get("assigned").is_some_and(py_truthy);
    job.origin_spoken = str_or(data, "origin_spoken", "");
    job.destination_spoken = str_or(data, "destination_spoken", "");
    job.deadline_covers_rest = data.get("deadline_covers_rest").is_some_and(py_truthy);
    job.deadline_covers_restart = data.get("deadline_covers_restart").is_some_and(py_truthy);
    job.deadline_rest_canadian = data.get("deadline_rest_canadian").is_some_and(py_truthy);
    job.seasonal_weight_limit = data
        .get("seasonal_weight_limit")
        .and_then(Value::as_object)
        .and_then(|limit| {
            let highway = limit.get("highway")?.as_str()?;
            let percent = u8::try_from(limit.get("percent")?.as_u64()?).ok()?;
            (1..=100).contains(&percent).then(|| SeasonalWeightLimit {
                highway: highway.to_string(),
                percent,
            })
        });
    job.team = data.get("team").is_some_and(py_truthy);
    if let Some(material) = ["hazmat", "un_number"]
        .iter()
        .filter_map(|field| data.get(*field).and_then(Value::as_str))
        .find_map(hazmat::hazmat_commodity_named)
        .filter(|m| m.cargo == cargo.key)
    {
        job.hazmat = Some(material);
    }
    job.urgency = LoadUrgency::from_key(data.get("urgency").and_then(Value::as_str).unwrap_or(""));
    job.ferry = data
        .get("ferry")
        .and_then(|v| serde_json::from_value(v.clone()).ok());
    job.tour_next_leg = data
        .get("tour_next_leg")
        .or_else(|| data.get("tour_next"))
        .and_then(Value::as_object)
        .and_then(job_from_payload)
        .map(Box::new);
    job.tour_leg_number = data
        .get("tour_leg_number")
        .and_then(Value::as_u64)
        .and_then(|n| u8::try_from(n).ok())
        .unwrap_or(0);
    job.personal_road_trip = data.get("personal_road_trip").is_some_and(py_truthy);
    Some(job)
}

/// Resolve legacy save city names to canonical keys, keeping speech intact.
///
/// Pre-slug payloads store display names ("Jackson, Michigan") in
/// `origin`/`destination` and no spoken fields. Capture the speakable form
/// first, then rewrite the identity to the current key so every world lookup
/// downstream sees canonical keys. Unknown cities pass through unchanged for
/// the caller's usual fallbacks.
pub fn normalize_job_cities(job: &mut Job, world: &World) {
    if job.origin_spoken.is_empty() {
        job.origin_spoken = world.spoken_city(&job.origin, None);
    }
    if job.destination_spoken.is_empty() {
        job.destination_spoken = world.spoken_city(&job.destination, None);
    }
    job.origin = world.resolve_city_key(&job.origin);
    job.destination = world.resolve_city_key(&job.destination);
    if let Some(next) = job.tour_next_leg.as_deref_mut() {
        normalize_job_cities(next, world);
    }
}

// Carriers really do pay empty (deadhead) miles, just at a reduced rate --
// there is no freight paying the bill, only the value of getting the truck
// to where freight is. 60 percent of the loaded per-mile floor is the
// industry's common shape for deadhead/reposition pay, so an ASSIGNED
// reposition (dispatch sent you, not a self-serve bobtail) pays that share
// of the carrier's loaded practical-mile rate (CompanyPayPlan.min_per_mile,
// the same floor a real load's wage is built on in
// business.company_driver_pay). A self-serve bobtail keeps paying nothing:
// that one is the driver's own choice to burn fuel, not dispatch's.
pub const ASSIGNED_REPOSITION_PAY_FRACTION: f64 = 0.6;

fn assigned_reposition_pay(miles: f64, carrier_key: Option<&str>) -> f64 {
    let plan = pay_plan_for_key(carrier_key);
    let base = plan.per_move.unwrap_or(miles * plan.min_per_mile);
    round_py_n(base * ASSIGNED_REPOSITION_PAY_FRACTION, 2)
}

/// An empty 'bobtail' run to relocate to a nearby city.
///
/// Reuses the normal delivery drive for fuel, weather, and save/resume, but
/// carries no cargo. A self-serve bobtail (`assigned=false`, the default) is
/// player-chosen commercial repositioning and pays nothing. The ELD records
/// driving time while moving and on-duty time while stopped. A carrier-assigned
/// reposition (`assigned=true`) pays a
/// reduced per-mile rate -- see ASSIGNED_REPOSITION_PAY_FRACTION. Either
/// way, on arrival the player simply parks at the destination city's hub and
/// can shop its dispatch board.
pub fn make_reposition_job(
    world: &World,
    origin: &str,
    destination: &str,
    assigned: bool,
    carrier_key: Option<&str>,
) -> Option<Job> {
    let origin = world.resolve_city_key(origin);
    let destination = world.resolve_city_key(destination);
    let route = world
        .supported_route(&origin, &destination, None)
        .ok()
        .flatten()?;
    let miles = round_py_n(route.miles(), 1);
    let dest = world.city(&destination).ok()?;
    let dest_loc = dest.locations.first();
    let pay = if assigned {
        assigned_reposition_pay(miles, carrier_key)
    } else {
        0.0
    };
    let mut job = Job::new(
        cargo_type("general").expect("general freight is on the catalog"),
        0.0,
        &origin,
        "company yard",
        &destination,
        miles,
        pay,
        required_hours(miles, Some(&route), Some(world), None) * 3.0 + 24.0,
    );
    job.origin_type = "company_yard".to_string();
    job.destination_location = match dest_loc {
        Some(loc) => loc.name.clone(),
        None => format!("{} yard", dest.name),
    };
    job.destination_type = match dest_loc {
        Some(loc) => loc.facility_type.clone(),
        None => "company_yard".to_string(),
    };
    job.bobtail = true;
    job.assigned = assigned;
    // Always state-qualified: a dispatch names places the player may never
    // have heard of, and "McCall, Idaho" orients where "McCall" cannot
    // (player request).
    job.origin_spoken = world.spoken_city(&origin, Some(true));
    job.destination_spoken = world.spoken_city(&destination, Some(true));
    Some(job)
}

/// Longest personal road trip, in route miles: about one day's drive.
/// Derived: the 11-hour daily driving limit (49 CFR 395.3(a)(3)) at 55 mph is
/// 605 miles, rounded down. Without it an owner-operator could cross the map
/// off the clock and owe only the one sleep on arrival.
pub const PERSONAL_ROAD_TRIP_MAX_MILES: f64 = 600.0;

/// An off-duty owner-operator personal road trip: empty tractor travel to a
/// reachable city up to [`PERSONAL_ROAD_TRIP_MAX_MILES`] away, with zero
/// deadline and zero hours-of-service burn. The caller checks the distance.
pub fn make_personal_road_trip_job(world: &World, origin: &str, destination: &str) -> Option<Job> {
    let mut job = make_reposition_job(world, origin, destination, false, None)?;
    job.deadline_game_h = 0.0;
    job.personal_road_trip = true;
    Some(job)
}

// Shortest job the dispatch board will offer. Cities stand for whole freight
// areas, so a haul below this is a trivial across-town hop (e.g. New York to
// Newark at 11 miles) rather than a real dispatch.
pub const MIN_JOB_DISTANCE_MI: f64 = 25.0;

// The dispatch board itself grows with seniority: proven drivers get shown
// more freight per visit. These are career-ladder unlocks, spoken at the
// matching level-up.
pub const BOARD_OFFER_LEVELS: &[(i64, usize)] = &[(6, 6), (10, 7), (12, 8), (31, 9)];
pub const BASE_BOARD_OFFERS: usize = 5;

// Specialized company drivers (level 11+) see endorsement freight weighted
// up instead of down, and premium-lane drivers (level 12+) see long freight
// favored on the board.
pub const SPECIALIZED_FREIGHT_LEVEL: i64 = 11;
pub const SPECIALIZED_FREIGHT_WEIGHT: f64 = 1.25;
// A driver who holds every credential a cargo class asks for is the driver
// dispatch calls for it. Before 2026-09-16 the board offered a hazmat holder
// 1.2 percent placarded and 0.25 percent bulk fuel map-wide (zero of 1,186
// staging deliveries), so the course and background check never paid back.
// The cargo weight multiplies at the shipper, and the shipper itself is
// favoured when it ships something the driver is credentialed for.
pub const HELD_CREDENTIAL_CARGO_WEIGHT: f64 = 4.0;
pub const HELD_CREDENTIAL_FACILITY_BONUS: f64 = 1.5;

/// Origin-selection multiplier for facilities tagged `thin_outbound`.
/// Keeps inbound (destination) weight unchanged while cutting how often the
/// pin is chosen as a shipper so inbound clearly outweighs outbound.
pub const THIN_OUTBOUND_ORIGIN_WEIGHT: f64 = 0.25;
pub const PREMIUM_LANE_LEVEL: i64 = 12;
pub const PREMIUM_LANE_LONG_HAUL_BIAS: f64 = 0.5;

/// The draw weight of a destination in the United States (Alaska included)
/// on a board whose carrier is based in Canada and whose origin is in
/// Canada. Every other destination, and every US-based carrier, keeps 1.
/// It is a draw weight, not a lane rule: the lane table in `cross_border`
/// still decides what may be hauled.
///
/// Derived. Target p = 0.192: the 2018 transborder share of long-distance
/// (25 km or more) for-hire shipments in Statistics Canada table
/// 23-10-0219-01, "Trucking Commodity Origin and Destination Survey,
/// shipments by shipment type" (10.0 M transborder of 52.0 M long-distance;
/// local shipments are all domestic, so long-distance = all minus local).
/// The survey counts for-hire carriers based in Canada; 2018 is its last
/// year. w is the value, found by bisection and rounded to three significant
/// figures, at which the reference fleet's US share of loads is p, capped
/// at 1. The fleet is 532 pairs at 3 levels, 1,596 cells of 20 boards of 8
/// loads; a cell whose boards post no load carries no share (6 cells at
/// the present calibration, so the mean is over 1,590).
///
/// Recalibrated 2026-12-10 again, with Delta, Nanaimo and Port Alberni on
/// the map. 555 pairs, 1,665 cells, 1,659 with loads: 40.37% with no
/// weight, 18.99% at w = 0.17 (under the range), 19.08% at 0.172, 19.14%
/// at 0.1738. Rounded to two figures the bisection gave 0.17, which fails,
/// so w now keeps three figures. Pooled, 29.8% of loaded miles.
///
/// Recalibrated 2026-12-10, after every load began going only to a town
/// that takes its freight (a pick steps past a spread town that takes
/// none), with the Newfoundland towns on the map. 551 pairs, 1,653 cells,
/// 1,647 with loads: 40.50% with no weight, 19.12% at w = 0.17 (19.04% at
/// 0.168). Pooled, 29.98% of loaded miles.
///
/// Recalibrated 2026-12-08, after boards began holding each carrier's
/// run-band minimum, with the Canadian nationals' minimum lowered from 400
/// to 250 miles in the same change (Orinks's choice: at 400 a level 1
/// Longspur driver in Toronto was sent only to the US). At 250: 41.71%
/// with no weight, 19.33% at w = 0.15 (19.10% at 0.1465). Pooled, 31.15%
/// of the fleet's loaded miles are on transborder loads, beside the
/// survey's 38.7% of tonne-kilometres (not fitted; see ROADMAP). At 400
/// the fleet measured 46.0% with no weight and needed w = 0.085. First calibrated 2026-11-25: 34.5% with no weight, 19.15% at
/// w = 0.29, 41.4% of loaded miles.
///
/// The reference fleet is assumed, not surveyed: every pair of a Canadian
/// carrier and a city where it hires and the home rule passes (the careers
/// the picker offers), each pair once, at levels 1, 8 and 20 in equal
/// parts, with every certificate granted by that level held. The locals and
/// Mattawa River are in it at zero, as the survey counts carriers that never
/// cross. Geography and the run band spread the share across boards: a
/// long-haul national stays well above p and a regional falls below it.
///
/// `canadian_border_share::the_reference_fleet_sits_in_the_survey_range`
/// recomputes the fleet share and fails outside 19.0 to 21.5%, the table's
/// 2014 to 2018 range; the ignored `calibrate_the_canadian_border_weight`
/// in the same file reproduces w.
pub const CANADIAN_BORDER_WEIGHT: f64 = 0.173;

/// Canonical from:to lane for dispatch-variety memory.
pub fn lane_key(world: &World, job: &Job) -> String {
    format!(
        "{}:{}",
        world.resolve_city_key(&job.origin),
        world.resolve_city_key(&job.destination)
    )
}

/// The same lane run the other way (`b:a` for `a:b`). A lane is recent in
/// both directions: a truck that just came up from Dallas has run the
/// Oklahoma City lane whichever way the next load points. None when the
/// key is not a from:to pair.
pub fn reverse_lane_key(lane: &str) -> Option<String> {
    let (from, to) = lane.split_once(':')?;
    if from.is_empty() || to.is_empty() {
        return None;
    }
    Some(format!("{to}:{from}"))
}

/// Whether `lane` or the same lane the other way is in `recent`.
pub fn lane_recent_either_way(recent: &[String], lane: &str) -> bool {
    recent.iter().any(|r| r == lane)
        || reverse_lane_key(lane).is_some_and(|back| recent.contains(&back))
}

/// The city the truck delivered from to get to `current_city`: the origin
/// of the most recent lane, when that lane ended here. None after a fresh
/// start, after a reposition that was not the last lane, or when the lane
/// memory and the parked city disagree (an old save, a playtest lever).
pub fn came_from_city(
    world: &World,
    recent_lanes: &[String],
    current_city: &str,
) -> Option<String> {
    let (from, to) = recent_lanes.first()?.split_once(':')?;
    if from.is_empty() || to != world.resolve_city_key(current_city) {
        return None;
    }
    Some(from.to_string())
}

// Dispatch does not plan a truck straight back where it came from. The city
// the truck just delivered from is on about this share of its next boards:
// it still turns up, as a real backhaul does, but it stops being the
// default. A weight would not do it: at the low levels the nearest city
// takes nearly every draw however it is scaled, so the return is gated off
// the board outright on the other boards, by the board's own seed. A board
// with few cities to choose from keeps it, so a town with one or two
// neighbours keeps its loads.
pub const RETURN_LANE_SHARE: f64 = 0.35;
/// Fewer cities in reach than this, and the straight return stays on.
pub const RETURN_LANE_MIN_POOL: usize = 4;
// Cities behind the truck (more than a right-angle turn back from the way it
// arrived) draw down to this much less than cities ahead or across, so a
// career's loads trace loops across the map instead of out-and-backs.
pub const BEHIND_HEADING_PENALTY: f64 = 0.5;

/// How many offers the dispatch board shows at this career level.
pub fn board_offer_count(level: i64) -> usize {
    let mut count = BASE_BOARD_OFFERS;
    for (min_level, offers) in BOARD_OFFER_LEVELS {
        if level >= *min_level {
            count = count.max(*offers);
        }
    }
    count
}

// Career-arc distance caps: short regional hops while learning the ropes,
// cross-country hauls unlocking as a progression reward around level 4-5.
pub const LEVEL_DISTANCE_CAPS: &[(i64, f64)] =
    &[(1, 300.0), (2, 450.0), (3, 650.0), (4, 850.0), (5, 1200.0)];
// Above level 5 the cap keeps growing gradually toward the longest supported
// coast-to-coast corridor (~2,800 miles). The old 500-mile-per-level growth
// blew past every real U.S. route by level 12, so haul length stopped feeling
// like progression; this keeps longer freight unlocking into the late teens.
pub const LEVEL_DISTANCE_CAP_STEP_MI: f64 = 120.0;
pub const MAX_DISPATCH_DISTANCE_MI: f64 = 3000.0;
/// what counts as a cross-country haul
pub const LONG_HAUL_MILES: f64 = 600.0;

/// `LEVEL_DISTANCE_CAPS[level]`.
pub fn level_distance_cap(level: i64) -> Option<f64> {
    LEVEL_DISTANCE_CAPS
        .iter()
        .find(|(l, _)| *l == level)
        .map(|(_, cap)| *cap)
}
