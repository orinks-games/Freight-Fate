//! The ferry terminal under a load (`FerryTerminalState`): the drive to the
//! port ends here, the truck checks in for its booked sailing (or the next
//! one, when the cutoff has passed), and boarding runs the passage and
//! starts the drive from the far terminal to the receiver.
//!
//! The booking and the check-in are `ff_core::models::jobs::ferry_lane`;
//! the passage is `ff_core::sim::ferry::apply_load_passage`.

use ff_core::data::ferries::ferries;
use ff_core::data::world_models::Route;
use ff_core::models::jobs::ferry_lane::CheckIn;
use ff_core::models::jobs::Job;
use ff_core::pyfmt::{fmt_grouped, round_py_n};
use ff_core::sim::ferry::{
    apply_load_passage, passage_duty_status, span_text, FarePayer, FerryEvent, FerryPassage,
    PassageDuty, Sailing,
};

use crate::app::GameContext;
use crate::impl_state_for_menu;
use crate::states::base::{Menu, MenuCore, MenuItem};
use crate::states::city::ferry::{arrival_line, ferry_clock, sail_and_arrive_at};
use crate::states::city::{launch_driving, DrivingLaunch, FerryCarry, LaunchAnnouncement};
use crate::states::city::{LoadedDepartureResume, DRIVE_PHASE_DELIVERY};
use crate::states::driving::DrivingState;
use crate::states::driving_core::{is_owner_operator, profile_mut_of, profile_of};
use crate::states::driving_menu_states::{keep_rows, DriveRef};
use crate::states::driving_rest_states::SAVE_ROW;

pub struct FerryTerminalState {
    menu: MenuCore<Self>,
    driving: DriveRef,
    /// The line spoken on opening: the check-in, or the rebooking.
    opening: String,
    rebooked: bool,
}

/// The terminal's name for the departure port of the load on `d`.
fn terminal_name(d: &DrivingState) -> String {
    let code = d
        .job
        .ferry
        .as_ref()
        .map(|f| f.from.clone())
        .unwrap_or_default();
    ferries()
        .and_then(|data| data.port(&code))
        .map(|port| port.terminal.clone())
        .unwrap_or_else(|| d.job.destination_location.clone())
}

impl FerryTerminalState {
    pub fn with_drive(driving: DriveRef, title: &str) -> Self {
        FerryTerminalState {
            menu: MenuCore::new(title),
            driving,
            opening: String::new(),
            rebooked: false,
        }
    }

    /// The drive parked in the lanes.
    pub fn drive(&self) -> &DriveRef {
        &self.driving
    }

    /// Open the screen over the drive that just pulled in: check in, save
    /// the drive with the passage where it now stands, then announce.
    pub fn open(ctx: &mut GameContext, driving: DriveRef, d: &mut DrivingState) -> Self {
        let mut state = Self::with_drive(driving, &terminal_name(d));
        state.check_in(ctx, d);
        let snapshot = d.snapshot(ctx);
        {
            let p = profile_mut_of(ctx);
            p.store_truck_condition(&d.trip.truck);
            p.active_trip = Some(snapshot);
        }
        ctx.save_profile();
        state.menu.items = state.rows(ctx, d);
        state.menu.index = 0;
        if state.rebooked {
            ctx.audio.play("ui/warning");
        }
        ctx.say(&state.opening);
        state
    }

    /// A saved drive checked in at the terminal resumes in the lanes, on the
    /// same sailing, instead of on the road short of the exit. None when the
    /// drive is not waiting for a ship.
    pub fn resume(ctx: &mut GameContext, drive: &crate::app::SharedState) -> Option<Self> {
        let driving = DriveRef::of(drive);
        driving.clone().with(ctx, |d, ctx| {
            Self::waiting_sailing(d)?;
            let mut state = Self::with_drive(driving, &terminal_name(d));
            state.check_in(ctx, d);
            d.set_status("Parked at the ferry terminal.");
            ctx.say_with(state.opening.clone(), crate::app::Say::queued());
            Some(state)
        })?
    }

    fn check_in(&mut self, ctx: &mut GameContext, d: &mut DrivingState) {
        let Some(data) = ferries() else {
            return;
        };
        let now = d.absolute_game_hour(ctx, None);
        let clock = ferry_clock(ctx);
        let world = ctx.world;
        let Some(outcome) = d
            .job
            .ferry
            .as_mut()
            .and_then(|f| f.check_in(world, data, now, clock))
        else {
            return;
        };
        let city = d
            .job
            .ferry
            .as_ref()
            .map(|f| world.spoken_city(&f.arrive_city, Some(true)))
            .unwrap_or_default();
        self.opening = match outcome {
            CheckIn::OnTime(sailing) => {
                let (sails, _) = sail_and_arrive_at(ctx, &sailing, now);
                format!("Checked in for the ferry to {city}. Sails {sails}.")
            }
            CheckIn::Rebooked { missed, booked } => {
                self.rebooked = true;
                let (sailed, _) = sail_and_arrive_at(ctx, &missed, now);
                let (sails, _) = sail_and_arrive_at(ctx, &booked, now);
                format!("The ferry to {city} sailed {sailed}. Rebooked for {sails}.")
            }
        };
    }

    fn waiting_sailing(d: &DrivingState) -> Option<Sailing> {
        match d.job.ferry.as_ref().map(|f| &f.passage) {
            Some(FerryPassage::Waiting(s)) => Some(s.clone()),
            _ => None,
        }
    }

    fn rows(&mut self, ctx: &mut GameContext, d: &mut DrivingState) -> Vec<MenuItem<Self>> {
        let mut items = Vec::new();
        if let Some(sailing) = Self::waiting_sailing(d) {
            let now = d.absolute_game_hour(ctx, None);
            let (sails, arrives) = sail_and_arrive_at(ctx, &sailing, now);
            let span = (sailing.arrives_h - now) * 60.0;
            let fare = if is_owner_operator(&profile_of(ctx).business_status) {
                format!(
                    " The fare, {} dollars, comes out of this load's pay.",
                    fmt_grouped(d.job.ferry_fare_usd(), 0)
                )
            } else {
                String::new()
            };
            let help =
                match passage_duty_status(profile_of(ctx).hos.rules, sailing.crossing_minutes()) {
                    PassageDuty::OffDuty
                        if ff_core::sim::hos::says_on_duty(&ctx.settings.hos_mode) =>
                    {
                        format!(
                            "Sails {sails}. You arrive {arrives}. {} off duty.{fare}",
                            span_text(span)
                        )
                    }
                    PassageDuty::OffDuty => format!(
                        "Sails {sails}. You arrive {arrives}. {} of rest.{fare}",
                        span_text(span)
                    ),
                    PassageDuty::SleeperBerth => format!(
                        "Sails {sails}. You arrive {arrives}. {} in the sleeper berth.{fare}",
                        span_text(span)
                    ),
                };
            items.push(
                MenuItem::new("Board the ferry", |s: &mut Self, ctx| s.board(ctx)).help(help),
            );
        }
        items.push(
            MenuItem::new(SAVE_ROW, |s: &mut Self, ctx| s.save_here(ctx))
                .help("Saves the drive at this stop."),
        );
        items
    }

    fn save_here(&mut self, ctx: &mut GameContext) {
        let name = self
            .driving
            .clone()
            .with(ctx, |d, ctx| {
                let snapshot = d.snapshot(ctx);
                let p = profile_mut_of(ctx);
                p.store_truck_condition(&d.trip.truck);
                p.active_trip = Some(snapshot);
                terminal_name(d)
            })
            .unwrap_or_default();
        ctx.save_profile();
        ctx.audio.play("ui/notify");
        ctx.say(&format!("Saved at {name}."));
    }

    /// Board: the passage, saved, the docking line, then the drive from the
    /// far terminal to the receiver.
    fn board(&mut self, ctx: &mut GameContext) {
        let Some(data) = ferries() else {
            return;
        };
        let Some(next) = self.driving.clone().with(ctx, |d, ctx| {
            let sailing = Self::waiting_sailing(d)?;
            let landed = FerryPassage::Waiting(sailing.clone())
                .next(FerryEvent::Sail)
                .and_then(|s| s.next(FerryEvent::Dock))?;
            let fare = d.job.ferry_fare_usd();
            let first_drive_h = d.trip.game_minutes / 60.0;
            let carry = FerryCarry::from_drive(d);
            // Under a load the fare is never paid at the window: it is
            // settled with the load on its own line, as tolls are
            // (`settlement::carrier_accessorial_charges`), for every
            // owner-operator; a company driver hears the line and pays
            // nothing.
            let payer = FarePayer::NotFromCash;
            let clock = ferry_clock(ctx);
            let docked_cal = sailing.arrives_h + clock.shift_h;
            let mode = ctx.settings.hos_mode.clone();
            let world = ctx.world;
            {
                // The drive to the port is spent: the career clock catches
                // up to the terminal before the crossing starts from it.
                let p = profile_mut_of(ctx);
                p.game_hours += first_drive_h;
                p.store_truck_condition(&d.trip.truck);
            }
            let outcome =
                apply_load_passage(profile_mut_of(ctx), world, data, &sailing, fare, payer)?;
            let mut job = d.job.clone();
            job.restore_final_stop();
            if let Some(f) = job.ferry.as_mut() {
                f.passage = landed;
                f.to_port_cities = d.route.cities.clone();
            }
            // The deadline stays where the booking put it: what is left
            // after the road to the port and the crossing.
            let spent_h = first_drive_h + outcome.span_min / 60.0;
            job.deadline_game_h = round_py_n((job.deadline_game_h - spent_h).max(0.0), 1);
            let line = arrival_line(ctx, &outcome, clock, docked_cal, &mode);
            let resume = LoadedDepartureResume {
                air_brake: Some(d.trip.truck.air_brake_snapshot()),
                engine_on: d.trip.truck.engine_on,
                speed_control_armed: false,
                speed_control_target_mph: None,
                trailer_refused: d.trailer_refused,
                team: None,
            };
            Some((job, carry, resume, line))
        }) else {
            return;
        };
        let Some((job, carry, resume, line)) = next else {
            return;
        };
        let Some(route) = far_side_route(ctx, &job) else {
            ctx.audio.play("ui/error");
            ctx.say("Dispatch cannot find a route for this load.");
            return;
        };
        ctx.audio.play("ui/notify");
        let mut launch = DrivingLaunch::new(
            job,
            route,
            DRIVE_PHASE_DELIVERY,
            LaunchAnnouncement::LoadedDeparture {
                lead: format!("{line} "),
            },
        );
        launch.resume = Some(resume);
        launch.ferry_carry = Some(carry);
        // The terminal screen covers the drive to the port; the drive from
        // the far port takes its place. The terminal menu under it stays
        // silent: it is the town the load left, not where the ship docked.
        // A drive resumed from a save at the terminal has nothing under it:
        // the terminal's town takes its place, silent, so the stack never
        // empties.
        if ctx.stack_len() > 1 {
            ctx.pop_state_with(true, false);
        } else {
            let town = crate::states::city::CityMenuState::new(ctx, false);
            ctx.replace_state_with(town, true, false);
        }
        launch_driving(ctx, launch);
    }
}

/// The road from the far terminal to the receiver: the town's streets when
/// the receiver is in the port town, else the road between the two.
fn far_side_route(ctx: &GameContext, job: &Job) -> Option<Route> {
    let arrive = job.ferry.as_ref()?.arrive_city.clone();
    let world = ctx.world;
    if world.resolve_city_key(&arrive) == world.resolve_city_key(&job.destination) {
        return world
            .facility_approach_route_with(
                &job.destination,
                &job.destination_location,
                ctx.settings.facility_streets,
            )
            .ok();
    }
    world
        .supported_route(&arrive, &job.destination, None)
        .ok()
        .flatten()
}

impl Menu for FerryTerminalState {
    fn touch_back_row(&self) -> bool {
        false
    }

    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let built = self
            .driving
            .clone()
            .call(self, ctx, |s, ctx, d| s.rows(ctx, d));
        keep_rows(built, &self.driving, &self.menu.items)
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        let current = self.current_text(ctx);
        ctx.say(&format!("{}. {current}", self.menu.title));
    }

    /// The truck is parked in the lanes: Escape leaves nothing to go back to.
    fn go_back(&mut self, _ctx: &mut GameContext) {}
}

impl_state_for_menu!(FerryTerminalState);
