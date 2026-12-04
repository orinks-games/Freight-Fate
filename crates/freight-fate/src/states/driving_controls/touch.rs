//! Touch gestures at the wheel: a gesture with a row in the touch bindings
//! runs the command the player gives it, with no menu in between. A step is
//! one step: Steer left on a flick is one lane, Raise the cruise target one
//! cruise step, Start the engine one start. "Take an exit, pull over or
//! confirm arrival" answers whatever the road is asking for ([`RoadOffer`]).

use crate::app::{GameContext, SayEvent};
use crate::bindings::{Action, TouchCommand, TouchLayer};
use crate::states::base::{InputEvent, Key, Mods};
use crate::states::driving::DrivingState;
use crate::states::driving_updates::live;
use crate::touch::{Gesture, RoadOffer};
use ff_core::sim::touch_clutch::TouchClutchEvent;
use ff_core::speech_pacing::SpeechCategory;
use ff_core::touch_mode::RoadFacts;

/// At or under this, the truck has come to rest for the stop's touch line.
const STOP_LINE_STANDSTILL_MPH: f64 = 0.05;

impl DrivingState {
    /// `true` when `gesture` has a driving row and ran (or deliberately did
    /// nothing); a fixed gesture is left to the key it stands for.
    ///
    /// Same contract as a key: a gesture is a request, so its answer may cut
    /// the line in progress.
    pub fn handle_touch_gesture(&mut self, ctx: &mut GameContext, gesture: Gesture) -> bool {
        let previous = ctx.player_asked_begin();
        let taken = self.run_touch_gesture(ctx, gesture);
        ctx.player_asked_end(previous);
        taken
    }

    fn run_touch_gesture(&mut self, ctx: &mut GameContext, gesture: Gesture) -> bool {
        if self.co_driver_driving()
            && matches!(
                gesture,
                Gesture::HoldUpperBegan | Gesture::DeepSwipeDownBegan
            )
        {
            return true;
        }
        match gesture {
            // Gas releases the parking brake, then drives.
            Gesture::HoldUpperBegan => {
                if self.trip.truck.parking_brake {
                    self.toggle_parking_brake(ctx);
                }
                return false;
            }
            // Moving, the deep swipe is the emergency brake the app holds;
            // stopped, it sets the parking brake.
            Gesture::DeepSwipeDownBegan => {
                if self.trip.truck.speed_mph() >= ctx.settings.touch_parking_brake_mph {
                    return false;
                }
                if self.trip.truck.parking_brake {
                    ctx.say("Parking brake set.");
                } else {
                    self.toggle_parking_brake(ctx);
                }
                return true;
            }
            _ => {}
        }
        let Some(command) = ctx.bindings.resolve(TouchLayer::Driving, gesture) else {
            return false;
        };
        self.run_touch_command(ctx, command);
        true
    }

    /// One touch command, whatever gesture it arrived on.
    fn run_touch_command(&mut self, ctx: &mut GameContext, command: TouchCommand) {
        // With speed control off, Raise the cruise target turns it on (at
        // the remembered speed, else this one) and Lower does nothing: a
        // brake swipe that lifts early reads as a flick down, and must not
        // set cruise.
        let engaged =
            self.speed_control_armed || self.keeper_mph.is_some() || self.cruise_mph.is_some();
        let command = match command {
            TouchCommand::Action(Action::CruiseUp) if !engaged => {
                if self.resume_target_mph.is_some() {
                    TouchCommand::Action(Action::CruiseResume)
                } else {
                    TouchCommand::Action(Action::Cruise)
                }
            }
            TouchCommand::Action(Action::CruiseDown) if !engaged => TouchCommand::Nothing,
            other => other,
        };
        // The co-driver's truck: the controls, the exits, the gate and the
        // engine are theirs, as the keys are.
        if self.co_driver_driving() {
            let theirs = match command {
                TouchCommand::Action(action) => {
                    !crate::states::driving_controls::keys::co_driver_leaves_to_player(action)
                }
                TouchCommand::AnswerRoad | TouchCommand::StartEngine | TouchCommand::StopEngine => {
                    true
                }
                _ => false,
            };
            if theirs {
                return;
            }
        }
        match command {
            // The automatic picks its own gears, so a shift flick does
            // nothing and says nothing.
            TouchCommand::Action(Action::ShiftUp | Action::ShiftDown)
                if self.trip.truck.transmission.automatic => {}
            // A step is one lane, whatever the lane keeping.
            TouchCommand::Action(Action::SteerLeft) => self.tap_lane_change(ctx, 1),
            TouchCommand::Action(Action::SteerRight) => self.tap_lane_change(ctx, -1),
            TouchCommand::Action(action) => self.run_key_action(ctx, action),
            TouchCommand::Pause => {
                ctx.audio.horn_stop();
                self.trip.truck.horn_on = false;
                self.push_pause_menu(ctx);
            }
            TouchCommand::CommandList => self.push_driving_commands(ctx),
            TouchCommand::AnswerRoad => self.answer_road(ctx),
            TouchCommand::StopSpeech => self.stop_event_voice(ctx),
            TouchCommand::Help => self.speak_driving_help(ctx),
            TouchCommand::PreviousMessage => review_message(ctx, Key::Comma),
            TouchCommand::NextMessage => review_message(ctx, Key::Period),
            TouchCommand::StartEngine => self.touch_engine(ctx, true),
            TouchCommand::StopEngine => self.touch_engine(ctx, false),
            TouchCommand::SetTiltLevel => self.set_tilt_level(ctx),
            TouchCommand::Nothing => {}
        }
    }

    /// "Take an exit, pull over or confirm arrival": whatever the road is
    /// asking for ([`RoadOffer`]).
    fn answer_road(&mut self, ctx: &mut GameContext) {
        match self.road_offer(ctx) {
            RoadOffer::Arrival => self.confirm_facility_arrival(ctx),
            RoadOffer::Stop => {
                live::set_stop_offer_open(false);
                self.run_key_action(ctx, Action::Rest);
                self.note_instruction_demonstrated(ctx, "rest");
            }
            RoadOffer::Exit | RoadOffer::PullOver | RoadOffer::None => {
                self.run_key_action(ctx, Action::TakeExit)
            }
        }
    }

    /// "Start the engine" and "Stop the engine". The engine stops only with
    /// the truck stopped: moving, a stop is most likely fingers that slipped
    /// on a horn hold, and does nothing.
    fn touch_engine(&mut self, ctx: &mut GameContext, start: bool) {
        if !start
            && self.trip.truck.engine_on
            && self.trip.truck.speed_mph() >= ctx.settings.touch_parking_brake_mph
        {
            return;
        }
        if self.trip.truck.engine_on == start {
            ctx.say(if start {
                "Engine already running."
            } else {
                "Engine already off."
            });
        } else {
            self.touch_toggle_engine(ctx);
        }
    }

    /// What a double tap answers right now, read off the gate, a trooper's
    /// pull-over and the exit window.
    pub fn road_offer(&self, ctx: &GameContext) -> RoadOffer {
        let window = self.exit_window_mi();
        let exit_in_window = self.ramp_mi.is_none()
            && (self.exit_signal_on
                || self.exit_stop.is_some()
                || self.trip.upcoming_stop(window).is_some()
                || self.destination_exit_response_s > 0.0);
        RoadOffer::from_road(RoadFacts {
            gate_asking: self.arrival_gate_query_text(ctx).is_some(),
            pull_over: self.pull_over.is_some(),
            stop_waiting: self.stop_waiting().is_some(),
            exit_in_window,
        })
    }

    /// Stopped on a stop's ramp, where the rest stop command opens the
    /// stop (`try_rest_stop`'s stopped branch: docking speed, a stop within
    /// a mile and a half) or checks in at the scale. `Some(true)` for a
    /// scale. A truck stopped on the highway near a stop is not waiting at
    /// it: the rest stop command would open it too, but nothing asked.
    pub fn stop_waiting(&self) -> Option<bool> {
        let ramp = self.ramp_stop.as_ref()?;
        if self.pull_over.is_some()
            || self.trip.truck.speed_mph() > crate::states::driving_core::DOCKING_MAX_MPH
        {
            return None;
        }
        self.trip.nearest_stop_within(1.5)?;
        Some(ramp.stop_type == "weigh_station")
    }

    /// On touch, the one line when a double tap starts to mean the stop
    /// the truck is waiting at, until the rest instruction retires.
    pub fn update_touch_stop_offer(&mut self, ctx: &mut GameContext) {
        if self.road_offer(ctx) != RoadOffer::Stop {
            self.stop_offer_line_said = false;
            live::set_stop_offer_open(false);
            return;
        }
        // The offer begins at docking speed, but the line waits for a
        // standstill: rolling the last few feet, the ramp callout is often
        // still speaking and a queued line behind it can be dropped.
        if self.stop_offer_line_said
            || self.trip.truck.speed_mph() > STOP_LINE_STANDSTILL_MPH
            || !ctx.touch_hints()
            || self.instruction_retired(ctx, "rest")
        {
            return;
        }
        self.stop_offer_line_said = true;
        live::set_stop_offer_open(true);
        let line = if self.stop_waiting() == Some(true) {
            "Double tap to check in."
        } else {
            "Double tap to pull in."
        };
        ctx.say_event_with(
            line,
            crate::app::SayEvent::queued()
                .priority(crate::speech::EventPriority::Important)
                .category(ff_core::speech_pacing::SpeechCategory::Navigation)
                .valid(live::stop_offer_open),
        );
    }

    /// A manual on touch takes neutral the moment the engine would lug in a
    /// tall gear, brake or no brake, where a keyboard driver's stalls at the
    /// lift. Before the truck updates: arm it for this frame.
    pub fn arm_touch_neutral(&mut self, ctx: &GameContext) {
        let driver = ctx.touch_hints() && !self.co_driver_driving();
        let truck = &mut self.trip.truck;
        truck.lug_to_neutral = driver && !truck.transmission.automatic;
    }

    /// After the truck updates: answer a neutral it took, once
    /// ([`ff_core::sim::touch_clutch::TouchClutch`]).
    pub fn answer_touch_neutral(&mut self, ctx: &mut GameContext) {
        if !self.trip.truck.take_lug_neutral() {
            return;
        }
        self.touch_clutch = self.touch_clutch.next(TouchClutchEvent::Lug);
        ctx.audio
            .play_bank("vehicle/shift_auto", "vehicle/gear_shift");
        let text = if self.instruction_retired(ctx, TOUCH_GEAR_FROM_NEUTRAL) {
            "Neutral."
        } else {
            "Neutral. Hold a pedal and flick up with a second finger for a gear."
        };
        ctx.say_event_with(text, SayEvent::new().category(SpeechCategory::Safety));
    }
}

/// The instruction the touch neutral line carries, retired after three
/// touch shifts from neutral into a gear.
pub const TOUCH_GEAR_FROM_NEUTRAL: &str = "gear_from_neutral";

impl DrivingState {
    /// "Set tilt level": tilt steering takes level again from the pose the
    /// phone is in, and says "Level set." once it has. With tilt steering
    /// off it does nothing and says nothing.
    pub fn set_tilt_level(&mut self, ctx: &mut GameContext) {
        if crate::app::tilt::wanted(&ctx.settings) {
            ctx.tilt.request_level();
        }
    }
}

/// Step through the message log, as Comma and Period do on every screen.
fn review_message(ctx: &mut GameContext, key: Key) {
    let press = InputEvent::KeyDown {
        key,
        mods: Mods::NONE,
        text: None,
        repeat: false,
    };
    crate::states::base::handle_message_review(ctx, &press);
}
