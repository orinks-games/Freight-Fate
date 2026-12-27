use ff_core::achievements::{increment_stat, int_stat};
use ff_core::models::business_constants::is_owner_operator;
use ff_core::models::enforcement::{
    BORDER_CA_FIRST_FINE_USD, BORDER_CA_SECOND_FINE_USD, BORDER_CA_THIRD_FINE_USD,
    BORDER_US_FIRST_FINE, BORDER_US_REPEAT_FINE,
};
use ff_core::pyfmt::fmt_grouped;
use ff_core::pyrandom::PyRandom;
use ff_core::sim::bond::BoothPapers;
use ff_core::sim::booth::{BoothApproach, BoothEvent, REMINDER_MI};
use ff_core::sim::hos;
use ff_core::sim::trip_models::BorderBooth;
use ff_core::speech_pacing::SpeechCategory;
use ff_core::units::{effective, UnitsEvent};

use crate::states::driving_updates::after_crossing::AfterCrossing;

use crate::app::{GameContext, SayEvent};
use crate::impl_state_for_menu;
use crate::speech::EventPriority;
use crate::states::base::{Menu, MenuCore, MenuItem};
use crate::states::driving::DrivingState;
use crate::states::driving_core::{
    advance_on_duty_clock, profile_mut_of, BORDER_PRIMARY_MIN, BORDER_SECONDARY_EXTRA_MIN,
    BORDER_SECONDARY_REFERRAL_CHANCE, LINE_CLOSE_UP_THROTTLE, LINE_CREEP_MPH,
    RAMP_ASSIST_DECEL_RELEASE_MPS2, RAMP_ASSIST_DECEL_START_MPS2, RAMP_ASSIST_HOLD_MI,
    WEIGH_STATION_BYPASS_MPH,
};
use crate::states::driving_menu_states::{push_over_drive, DriveRef};
use crate::states::driving_stops::assist_servo_brake;
use crate::states::driving_updates::live;

/// How far ahead of a customs booth All assists takes the stop: past the
/// half-mile reminder, room to brake from highway speed.
pub(crate) const BOOTH_ASSIST_LOOKAHEAD_MI: f64 = 1.5;
const METERS_PER_MILE: f64 = 1609.344;
pub(super) const BOOTH_APPROACH_GROUP: &str = "customs_approach";

/// How far past a change of country the units wait for the crossing call
/// to carry their line, and how long a crossing call holds them against a
/// map that places the line a little differently.
const UNITS_LINE_GRACE_MI: f64 = 0.3;

const US_BORDER_STAT: &str = "border_reports_missed_us";
const CA_BORDER_STAT: &str = "border_reports_missed_ca";

impl DrivingState {
    /// Move the Automatic units to the country under the truck. The line
    /// that the units changed follows the crossing call (see
    /// `units_line_for_crossing`); this says it on its own only when the
    /// map changed country with no crossing call within
    /// [`UNITS_LINE_GRACE_MI`]. The trip's spoken distances follow.
    pub fn follow_units(&mut self, ctx: &mut GameContext) {
        let position = self.trip.position_mi;
        if position >= self.units_hold_mi {
            let country = self.trip.country_at(position);
            let mode = ctx.settings.units_mode();
            let changes = !country.is_empty() && effective(mode, &country) != ctx.settings.units();
            if !changes {
                self.units_due_mi = None;
                ctx.settings.move_units(UnitsEvent::TruckIn(country));
            } else {
                let due = *self.units_due_mi.get_or_insert(position);
                if position - due >= UNITS_LINE_GRACE_MI {
                    self.units_due_mi = None;
                    if let Some(line) = ctx.settings.move_units(UnitsEvent::TruckIn(country)) {
                        self.queue_after_crossing(
                            AfterCrossing::Units,
                            line,
                            Some(SpeechCategory::Navigation),
                        );
                    }
                }
            }
        }
        self.trip.set_imperial(ctx.settings.imperial());
    }

    /// The units line to queue after a crossing call into `into_state`, when
    /// Automatic changes the units there. Moves the units at once, so every
    /// readout after the call is in the new ones.
    pub fn units_line_for_crossing(
        &mut self,
        ctx: &mut GameContext,
        into_state: &str,
    ) -> Option<&'static str> {
        let country = self.trip.country_of_state(into_state);
        if country.is_empty() || country == ctx.settings.units_place.country() {
            return None;
        }
        self.units_due_mi = None;
        self.units_hold_mi = self.trip.position_mi + UNITS_LINE_GRACE_MI;
        let line = ctx.settings.move_units(UnitsEvent::TruckIn(country));
        self.trip.set_imperial(ctx.settings.imperial());
        line
    }

    /// The inspection or escort still in progress takes precedence over
    /// a later crossing on an in-bond load.
    pub(crate) fn booth_status(&self) -> Option<(BoothApproach, f64)> {
        let booths = &self.trip.border_booths;
        let booth = booths
            .iter()
            .find(|b| b.approach.awaiting_clearance())
            .or_else(|| self.customs_booth_ahead())
            .or_else(|| {
                booths
                    .iter()
                    .rev()
                    .find(|b| b.approach == BoothApproach::Cleared)
            })?;
        Some((
            booth.approach,
            (booth.at_mi - self.trip.position_mi).max(0.0),
        ))
    }

    /// Pause empties the voice queue. Repeat only a call still waiting
    /// there, at the actual distance when the drive continues.
    pub(crate) fn prepare_customs_pause(&mut self, ctx: &GameContext) {
        if ctx.holds_group(BOOTH_APPROACH_GROUP) {
            for booth in &mut self.trip.border_booths {
                booth.approach = booth.approach.next(BoothEvent::SpeechPaused);
            }
        }
    }

    pub fn check_border_approach(&mut self, ctx: &mut GameContext) {
        // The booth's notice and reminder are the player's. The co-driver
        // stops and clears customs with neither (`driving_team::customs`);
        // a player who takes the wheel back before the booth hears them.
        if self.co_driver_driving() {
            return;
        }
        let Some(index) = self.trip.next_booth_index() else {
            return;
        };
        let notice_mi = self.scale_notice_lookahead_mi(ctx).max(2.0);
        let booth = &mut self.trip.border_booths[index];
        let at_mi = booth.at_mi;
        let ahead = at_mi - self.trip.position_mi;
        let before = booth.approach;
        let after = before.next(BoothEvent::Approach {
            ahead_mi: ahead,
            notice_mi,
        });
        if before == after {
            return;
        }
        // A held port name gives way to the stop instruction. Neither
        // should expire just because the road voice was busy.
        let opts = SayEvent::queued()
            .category(SpeechCategory::Navigation)
            .keep()
            .group(BOOTH_APPROACH_GROUP);
        let (text, opts) = match after {
            BoothApproach::Noticed => (
                format!(
                    "{} in {}, {}. Every truck stops at the customs booth.",
                    booth.name,
                    ctx.settings.short_distance_text(ahead),
                    booth.agency
                ),
                opts.priority(EventPriority::Important)
                    .valid(move || live::position_mi() < at_mi - REMINDER_MI),
            ),
            BoothApproach::Reminded => {
                // A resumed drive or hand-back can start only feet away.
                // Short imperial distances bottom out at a quarter mile.
                let short_distance_text = if ahead < 0.25 {
                    ctx.settings.distance_text(ahead, true)
                } else {
                    ctx.settings.short_distance_text(ahead)
                };
                (
                    format!("Customs booth in {short_distance_text}. Stop at the booth."),
                    opts.priority(EventPriority::Critical)
                        .valid(move || live::position_mi() < at_mi),
                )
            }
            _ => return,
        };
        booth.approach = after;
        self.refresh_live_facts();
        if before == BoothApproach::Ahead {
            ctx.audio
                .play_with("events/weigh_station_warning", 0.7, 0.0);
        }
        ctx.say_event_with(text, opts);
    }

    /// Whether the truck stops itself at customs booths: the setting that
    /// stops it at an open scale (`scale_stop_is_assisted`), full lane
    /// keeping with facility stopping assistance, which is All assists.
    /// Lower levels leave the stop to the driver. The co-driver drives on
    /// All assists, so they stop at every booth the same way.
    pub fn booth_stop_is_assisted(&self, ctx: &GameContext) -> bool {
        ctx.settings.lane_is_automated() && ctx.settings.destination_approach_assist
    }

    /// All assists brakes the truck to a stop at the next customs booth the
    /// way route-transition assistance stops it at a red light: it starts
    /// braking when the stop needs the assist's engagement rate, eases off
    /// below its release rate, closes up at a crawl if it stopped short, and
    /// at the booth the clearance opens as when the driver stops by hand.
    /// No line of its own: the booth's notice and reminder say it.
    pub fn update_booth_stop_assist(&mut self, ctx: &mut GameContext) {
        let booth = (self.booth_stop_is_assisted(ctx)
            && self.pull_over.is_none()
            && self.ramp_mi.is_none()
            && self.pending_border_clearance.is_none())
        .then(|| self.next_booth_ahead(BOOTH_ASSIST_LOOKAHEAD_MI))
        .flatten();
        let Some(booth) = booth else {
            self.booth_stop_brake = 0.0;
            self.booth_close_up = false;
            self.trip.booth_stop_active = false;
            return;
        };
        let gap_mi = (booth.at_mi - self.trip.position_mi).max(0.0);
        let speed = self.trip.truck.speed_mph();
        if speed <= 3.0 && gap_mi <= RAMP_ASSIST_HOLD_MI {
            // At the booth: the same stop and clearance as by hand.
            self.booth_stop_brake = 0.0;
            self.booth_close_up = false;
            self.trip.booth_stop_active = false;
            self.enforcement_events
                .insert(format!("border-booth:{}", booth.key));
            self.stop_for_border(ctx);
            self.open_border_clearance(ctx, booth);
            return;
        }
        let v = self.trip.truck.velocity_mps.max(0.0);
        let needed = v * v / (2.0 * (gap_mi * METERS_PER_MILE).max(1.0));
        let braking = self.booth_stop_brake > 0.0;
        if needed >= RAMP_ASSIST_DECEL_START_MPS2
            || (braking && needed >= RAMP_ASSIST_DECEL_RELEASE_MPS2)
        {
            if !braking && !self.booth_close_up {
                // Cruise and the keeper hand back to the brake.
                self.pause_speed_control(ctx, true);
            }
            self.booth_close_up = false;
            self.trip.booth_stop_active = true;
            self.booth_stop_brake =
                assist_servo_brake(self.booth_stop_brake, needed, &self.trip.truck);
            let truck = &mut self.trip.truck;
            truck.throttle = 0.0;
            truck.brake = truck.brake.max(self.booth_stop_brake);
            return;
        }
        self.booth_stop_brake = 0.0;
        if speed <= 3.0 {
            // Stopped short of the booth: close up to it at a crawl, then
            // brake again for the stop.
            self.booth_close_up = true;
        }
        if self.booth_close_up && speed < LINE_CREEP_MPH {
            let truck = &mut self.trip.truck;
            truck.brake = 0.0;
            truck.throttle = truck.throttle.max(LINE_CLOSE_UP_THROTTLE);
        }
    }

    /// The first booth ahead within `lookahead` miles that the truck has
    /// not yet stopped at, run or been cleared through.
    fn next_booth_ahead(&self, lookahead: f64) -> Option<BorderBooth> {
        self.customs_booth_ahead()
            .filter(|booth| booth.at_mi - self.trip.position_mi <= lookahead)
            .cloned()
    }

    pub fn check_border_booth_crossing(&mut self, ctx: &mut GameContext, previous_mi: f64) -> bool {
        let position = self.trip.position_mi;
        let booth = self
            .trip
            .border_booths
            .iter()
            .find(|booth| {
                previous_mi < booth.at_mi && booth.at_mi <= position && booth.approach.approaching()
            })
            .cloned();
        let Some(booth) = booth else {
            return false;
        };

        self.enforcement_events
            .insert(format!("border-booth:{}", booth.key));
        // The co-driver never runs a booth: one who reaches it moving is
        // stopped there and cleared.
        let running =
            self.trip.truck.speed_mph() > WEIGH_STATION_BYPASS_MPH && !self.co_driver_driving();
        if !running {
            self.stop_for_border(ctx);
            self.open_border_clearance(ctx, booth);
            return true;
        }

        self.trip.update_booth(&booth, BoothEvent::Run);
        ctx.discard_held_group(BOOTH_APPROACH_GROUP);
        if self.enforcement_bypassed(ctx) {
            if self.pull_over.is_some() {
                self.pending_border_clearance = Some(booth);
            } else {
                self.stop_for_border(ctx);
                self.open_border_clearance(ctx, booth);
            }
            return true;
        }

        if self.pull_over.is_some() {
            self.pending_border_clearance = Some(booth);
            return true;
        }

        // AMPS retains C023 records for 12 months; the game simplifies that
        // to lifetime per-profile counts for each country.
        let (fine, penalty) = border_penalty_and_record(ctx, &booth);
        self.pending_border_clearance = Some(booth.clone());
        // Who pays is the stop's outcome line ("paid by your carrier" for a
        // company driver), so the officer's summary names only the penalty:
        // saying it in both had the carrier paying twice in one breath
        // (agent drive, 2026-11-22).
        let summary = format!(
            "At {}, {} stopped the truck for running the customs booth: {}.",
            booth.name, booth.agency, penalty
        );
        let lights_message = format!(
            "{} Signal with {} and stop on the shoulder.",
            border_chase_line(&booth),
            ctx.control_hint("take_exit")
        );
        self.begin_enforcement_pull_over(
            ctx,
            "border_port_running",
            "Ran the port of entry",
            &summary,
            fine,
            hos::HOS_REPUTATION_HIT,
            BORDER_ESCORT_LINE,
            &lights_message,
        );
        true
    }

    /// A background save can land while the officer is still waiting.
    /// An active pull-over returns here through its own roadside menu.
    pub(crate) fn resume_customs_if_due(&mut self, ctx: &mut GameContext) -> bool {
        if self.pull_over.is_some() {
            return false;
        }
        let Some(booth) = self.pending_border_clearance.take() else {
            return false;
        };
        self.stop_for_border(ctx);
        self.open_border_clearance(ctx, booth);
        true
    }

    fn stop_for_border(&mut self, ctx: &mut GameContext) {
        // A booth is a stop on the way, not an arrival: nothing departs from
        // it, so the arrival kind of pause was never lifted and cruise stayed
        // off for the rest of the trip (player report, 2026-12-03). Paused
        // the transit way, it comes back once the truck rolls on cleared.
        self.pause_speed_control(ctx, true);
        self.trip.truck.velocity_mps = 0.0;
        self.trip.truck.throttle = 0.0;
        self.trip.truck.brake = 1.0;
        self.trip.truck.set_parking_brake();
        self.settle_engine_to_idle(ctx);
    }

    pub fn open_border_clearance(&mut self, ctx: &mut GameContext, booth: BorderBooth) {
        self.trip.update_booth(&booth, BoothEvent::Stop);
        self.pending_border_clearance = None;
        // The co-driver clears customs alone (owner ruling, 2026-11-28):
        // no officer's questions, one note for the player.
        if self.co_driver_driving() {
            self.co_driver_clears_customs(ctx, &booth);
            return;
        }
        let papers = self.trip.booth_papers(&booth);
        let mut state = BorderClearanceState::new(ctx, booth, papers);
        state.enter(ctx);
        ctx.discard_held_group(BOOTH_APPROACH_GROUP);
        push_over_drive(ctx, state);
    }

    /// What a clearance at `booth` does, whoever is at the window: the
    /// booth is cleared, the primary inspection's minutes (and the
    /// secondary's on a referral) go on the driver's logbook as on duty,
    /// and the truck stands at the booth on its parking brake, saved.
    /// Returns whether the truck was referred to secondary inspection.
    pub fn clear_customs(&mut self, ctx: &mut GameContext, booth: &BorderBooth) -> bool {
        let referred = border_secondary_referral(self.trip_seed, &booth.key);
        let extra_minutes = if referred {
            BORDER_SECONDARY_EXTRA_MIN
        } else {
            0.0
        };
        let minutes = BORDER_PRIMARY_MIN + extra_minutes;
        self.trip.update_booth(booth, BoothEvent::Clear);
        self.trip.clear_booth(booth);
        advance_on_duty_clock(
            self,
            ctx,
            minutes,
            Some("on_duty_not_driving"),
            "customs clearance",
        );
        self.trip.truck.velocity_mps = 0.0;
        self.trip.truck.throttle = 0.0;
        self.trip.truck.brake = 1.0;
        self.trip.truck.set_parking_brake();
        self.settle_engine_to_idle(ctx);
        if ctx.profile.is_some() {
            let snapshot = self.snapshot(ctx);
            profile_mut_of(ctx).active_trip = Some(snapshot);
            ctx.save_profile();
        }
        referred
    }
}

/// Spoken once the port-running stop is settled, before customs reopens.
pub const BORDER_ESCORT_LINE: &str = "Officers escort you and the truck back to the port.";

/// Who comes after a truck that ran the booth: Border Patrol on the US
/// side, the RCMP on the Canadian side.
pub fn border_chase_line(booth: &BorderBooth) -> &'static str {
    if booth.entering_country == "CA" {
        "An RCMP cruiser is behind you with its lights on."
    } else {
        "A Border Patrol vehicle is behind you with its lights on."
    }
}

/// Whether a port-running penalty lands on the carrier rather than the
/// driver's own money: true for a company driver, false for an
/// owner-operator, who is the carrier that pays.
pub fn border_penalty_charged_to_carrier(ctx: &GameContext) -> bool {
    ctx.profile
        .as_ref()
        .is_some_and(|profile| !is_owner_operator(&profile.business_status))
}

fn border_penalty_and_record(ctx: &mut GameContext, booth: &BorderBooth) -> (f64, String) {
    match booth.entering_country.as_str() {
        "US" => {
            let profile = profile_mut_of(ctx);
            let prior = int_stat(profile, US_BORDER_STAT);
            let (fine, penalty) = if prior == 0 {
                (
                    BORDER_US_FIRST_FINE,
                    format!(
                        "a {} US dollar civil penalty",
                        fmt_grouped(BORDER_US_FIRST_FINE, 0)
                    ),
                )
            } else {
                (
                    BORDER_US_REPEAT_FINE,
                    format!(
                        "a {} US dollar civil penalty",
                        fmt_grouped(BORDER_US_REPEAT_FINE, 0)
                    ),
                )
            };
            increment_stat(profile, US_BORDER_STAT);
            (fine, penalty)
        }
        "CA" => {
            let profile = profile_mut_of(ctx);
            let prior = int_stat(profile, CA_BORDER_STAT);
            let (fine, cad) = match prior {
                0 => (BORDER_CA_FIRST_FINE_USD, 2_000.0),
                1 => (BORDER_CA_SECOND_FINE_USD, 4_000.0),
                _ => (BORDER_CA_THIRD_FINE_USD, 8_000.0),
            };
            let penalty = format!(
                "a {} Canadian dollar penalty, charged as {} US dollars",
                fmt_grouped(cad, 0),
                fmt_grouped(fine, 0)
            );
            increment_stat(profile, CA_BORDER_STAT);
            (fine, penalty)
        }
        _ => (0.0, String::new()),
    }
}

pub fn border_secondary_referral(trip_seed: i64, key: &str) -> bool {
    let mut rng = PyRandom::new_from_str(&format!("{}:border-secondary:{key}", trip_seed));
    rng.random() < BORDER_SECONDARY_REFERRAL_CHANCE
}

/// What the officer says on clearing the truck.
pub fn clearance_line(papers: BoothPapers, referred: bool, country: &str) -> String {
    match (papers, referred) {
        (BoothPapers::Ordinary, false) => format!("Cleared. Welcome to {country}."),
        (BoothPapers::Ordinary, true) => format!(
            "Referred to secondary inspection. Officers examine the trailer for 45 minutes, then \
             clear you. Welcome to {country}."
        ),
        (BoothPapers::EnteringInBond, false) => {
            format!("Cleared in bond. Welcome to {country}.")
        }
        (BoothPapers::EnteringInBond, true) => format!(
            "Referred to secondary inspection. Officers examine the trailer for 45 minutes, then \
             clear you in bond. Welcome to {country}."
        ),
        (BoothPapers::ClosingBond, false) => {
            format!("Cleared. The bond is closed. Welcome to {country}.")
        }
        (BoothPapers::ClosingBond, true) => format!(
            "Referred to secondary inspection. Officers examine the trailer for 45 minutes, then \
             clear you. The bond is closed. Welcome to {country}."
        ),
    }
}

pub struct BorderClearanceState {
    menu: MenuCore<Self>,
    driving: DriveRef,
    booth: BorderBooth,
    /// What this booth checks on this load (`sim::bond`).
    papers: BoothPapers,
}

impl BorderClearanceState {
    pub fn new(ctx: &GameContext, booth: BorderBooth, papers: BoothPapers) -> Self {
        Self {
            menu: MenuCore::new(&booth.name),
            driving: DriveRef::active(ctx),
            booth,
            papers,
        }
    }

    fn opening_line(&self) -> String {
        let (booth, agency) = (&self.booth.name, &self.booth.agency);
        match self.papers {
            BoothPapers::Ordinary => format!(
                "{booth}, {agency}. The officer asks for your passport and checks the eManifest \
                 filed for this load."
            ),
            BoothPapers::EnteringInBond => format!(
                "{booth}, {agency}. The officer asks for your passport and checks the in-transit \
                 manifest and bond for this load."
            ),
            BoothPapers::ClosingBond => format!(
                "{booth}, {agency}. The officer asks for your passport and checks the in-transit \
                 manifest for this load."
            ),
        }
    }

    fn answer_officer(&mut self, ctx: &mut GameContext) {
        let booth = self.booth.clone();
        let referred = self
            .driving
            .clone()
            .with(ctx, |driving, ctx| driving.clear_customs(ctx, &booth));
        let Some(referred) = referred else {
            return;
        };

        let country = if self.booth.entering_country == "CA" {
            "Canada"
        } else {
            "the United States"
        };
        let result = clearance_line(self.papers, referred, country);
        ctx.pop_state();
        ctx.say(&result);
        ctx.award_achievement("first_customs");
    }
}

impl Menu for BorderClearanceState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, _ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        vec![MenuItem::new(
            "Answer the officer's questions and hand over your documents",
            |state: &mut Self, ctx| state.answer_officer(ctx),
        )]
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        ctx.say(&self.opening_line());
        let action = self.current_text(ctx);
        ctx.say(&action);
    }

    fn go_back(&mut self, ctx: &mut GameContext) {
        ctx.say("Customs has to clear you before you drive on.");
    }
}

impl_state_for_menu!(BorderClearanceState);
