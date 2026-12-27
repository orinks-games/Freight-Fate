//! F1: the driving layout, spoken for whichever device is in use.
//!
//! The help texts are long and player-facing word for word. Each spoken
//! sentence is one whole literal, joined with spaces, so the translation
//! catalog can carry every sentence as a unit instead of loose fragments.

use crate::app::GameContext;
use crate::bindings::Action;
use crate::states::driving::DrivingState;
use crate::states::driving_core::*;

const TOGGLE_DIRECTION_HELP: &str =
    "To change direction, stop and choose Reverse or Shift up from Driving commands, Gears and engine brake. Gas drives in either direction.";

impl DrivingState {
    /// `_objective_help()`.
    pub fn objective_help(&self, ctx: &GameContext) -> String {
        if self.phase == DRIVE_PHASE_PICKUP {
            return format!(
                "Pickup: drive to {}, stop at the gate, check in and load. ",
                self.pickup_facility_text(ctx)
            );
        }
        "At your destination, stop, then dock and deliver. ".to_string()
    }

    /// `_speak_driving_help()`: keyboard or controller layout, following the
    /// device in use.
    pub fn speak_driving_help(&mut self, ctx: &mut GameContext) {
        self.note_instruction_demonstrated(ctx, "help");
        if ctx.controller.device() == "controller" {
            self.speak_controller_help(ctx);
        } else if ctx.controller.device() == ff_core::input_hints::TOUCH {
            self.speak_touch_help(ctx);
        } else {
            self.speak_keyboard_help(ctx);
        }
    }

    /// `_speak_keyboard_help()`.
    ///
    /// Every key named here comes from the player's own table
    /// (`ctx.bindings`), so a moved shortcut is taught under its new name.
    pub fn speak_keyboard_help(&mut self, ctx: &mut GameContext) {
        let n = |action: Action| ctx.bindings.spoken(action);
        let up = n(Action::Accelerate);
        let down = n(Action::Brake);
        let emergency_brake = n(Action::EmergencyBrake);
        let cruise = n(Action::Cruise);
        let cruise_resume = n(Action::CruiseResume);
        let exit = n(Action::TakeExit);
        let clock = n(Action::Clock);
        let radio = n(Action::Radio);
        let favorite = n(Action::RadioFavorite);
        let remove_favorite = n(Action::RadioRemoveFavorite);
        let radio_status = n(Action::RadioStatus);
        let now_playing = n(Action::RadioNowPlaying);
        let radio_app = n(Action::RadioApp);
        let status = n(Action::Status);
        let engine = n(Action::Engine);
        let parking_brake = n(Action::ParkingBrake);
        let speed = n(Action::Speed);
        let speed_limit = n(Action::SpeedLimit);
        let grade = n(Action::Grade);
        let fuel = n(Action::Fuel);
        let reefer = n(Action::Reefer);
        let apu = n(Action::Apu);
        let hos_wheel = n(Action::HosWheel);
        let hos_break = n(Action::HosBreak);
        let hos_drive = n(Action::HosDrive);
        let route = n(Action::Route);
        let place_state = n(Action::PlaceState);
        let place_road = n(Action::PlaceRoad);
        let place_town = n(Action::PlaceTown);
        let place_direction = n(Action::PlaceDirection);
        let place_county = n(Action::PlaceCounty);
        let weather = n(Action::Weather);
        let lane = n(Action::Lane);
        let lane_locator = n(Action::LaneLocator);
        let mirror_left = n(Action::MirrorLeft);
        let mirror_right = n(Action::MirrorRight);
        let last_announcement = n(Action::LastAnnouncement);
        let cb = n(Action::Cb);
        let copy_last = n(Action::CopyLastSpoken);
        let upcoming = n(Action::Upcoming);
        let safe_speed = n(Action::SafeSpeed);
        let left = n(Action::SteerLeft);
        let right = n(Action::SteerRight);
        let straighten = n(Action::Straighten);
        let rest = n(Action::Rest);
        let horn = n(Action::Horn);
        let engine_brake = n(Action::EngineBrake);
        let jake1 = n(Action::JakeStage1);
        let jake2 = n(Action::JakeStage2);
        let jake3 = n(Action::JakeStage3);
        let auto_jake = n(Action::AutoJake);
        let transmission_mode = n(Action::TransmissionMode);
        let window = n(Action::DriverWindow);
        let fan = n(Action::Fan);
        let climate = n(Action::Climate);
        let wipers = n(Action::Wipers);

        // Each spoken sentence is one whole literal, so a catalog can
        // translate it as a unit. Sentences are joined with a space.
        let mut lines: Vec<String> = Vec::new();
        if ctx.settings.toggle_pedals {
            lines.push(format!(
                "Press {up} for gas or {down} for brake. Press again to release."
            ));
            lines.push(TOGGLE_DIRECTION_HELP.to_string());
        } else {
            lines.push(format!("Hold {up} to accelerate, {down} to brake."));
            if ctx.settings.pedal_latch != "off" {
                lines.push(
                    "Tap the brake, then press again and hold half a second to latch it \
                 hands-free."
                        .to_string(),
                );
                lines.push("A click means it is latched.".to_string());
                lines.push(format!(
                    "{down} once releases it, and so does the accelerator."
                ));
                lines.push("The throttle key never latches.".to_string());
            }
            lines.push(format!(
                "In automatic, stop, release {down}, then press and hold it again to reverse."
            ));
            lines.push(format!(
                "While reversing, stop with {up}, release, then hold it again for forward."
            ));
            lines.push("A brake held through a stop keeps the truck stopped.".to_string());
        }
        lines.push(format!(
            "Hold {emergency_brake} for the emergency brake, the hardest possible stop."
        ));
        lines.push(format!(
            "{cruise} starts cruise. It follows traffic on open roads \
             and holds the limit in low-speed zones."
        ));
        lines.push("Weather widens the gap.".to_string());
        lines.push(
            "Cruise eases early for a sharp posted-limit drop, and in low-speed zones \
             for the next turn or the next lower limit."
                .to_string(),
        );
        lines.push("Braking cancels it.".to_string());
        lines.push("Cruise pauses at the planned pickup and resumes once you leave.".to_string());
        lines.push(
            "Plus and minus, including the keypad keys, change the cruise speed by five."
                .to_string(),
        );
        lines.push("Cruise never holds more than five over the posted limit.".to_string());
        lines.push("Control with plus or minus changes it by one.".to_string());
        lines.push(format!("{cruise_resume} resumes the last cruise speed."));
        lines.push(format!(
            "Parked with the parking brake set, {cruise} runs the engine at a fast idle."
        ));
        lines.push(
            "Plus and minus adjust the fast idle, and releasing the parking brake drops it."
                .to_string(),
        );
        lines.push(format!(
            "{exit} signals for the next announced route exit, by number when known, \
             or cancels that signal."
        ));
        lines.push(
            "Unless lane keeping is on full, move to the right lane, then steer right \
             into the exit lane where it opens."
                .to_string(),
        );
        lines.push(
            "Keep road speed until the exit lane, then brake to the exit speed before the ramp curve."
                .to_string(),
        );
        lines.push(
            "Ramps usually end at a traffic light or stop sign, called out on the way down."
                .to_string(),
        );
        lines.push(format!(
            "When a trooper signals you to pull over for speeding, a scale bypass, or \
             unsafe equipment, {exit} signals the pull-over."
        ));
        lines.push("Then brake to a stop.".to_string());
        lines.push(
            "Ignoring the lights brings failure-to-stop warnings, then a stop that \
             cancels the load: a major offense."
                .to_string(),
        );
        lines.push(format!("{clock} also speaks the date and season."));
        lines.push(format!("{radio} turns the radio on or off."));
        lines.push(
            "Page Down or apostrophe tunes to the next station, Page Up or semicolon to \
             the previous one."
                .to_string(),
        );
        lines.push("Control with a tuning key jumps a category.".to_string());
        lines.push(
            "Shift with a tuning key changes the radio volume in 10 percent steps, with \
             the radio on or off."
                .to_string(),
        );
        lines.push(format!(
            "{favorite} saves the station as a favorite. {remove_favorite} removes it from favorites."
        ));
        lines.push(format!(
            "{radio_status} speaks station, favorite status, volume, and streamer-safe status."
        ));
        lines.push(format!(
            "{now_playing} speaks the song when the station sends it."
        ));
        lines.push(format!(
            "{radio_app} opens the Radio app to search the dial, tune by name, and keep \
             favorites."
        ));
        lines.push(format!(
            "{engine} starts the engine, and stops it only below 5 miles per hour."
        ));
        lines.push("Air pressure must build before the truck can move.".to_string());
        lines.push(format!(
            "{parking_brake} sets or releases the parking brake."
        ));
        lines.push("It needs 100 psi of air.".to_string());
        lines.push(self.objective_help(ctx).trim_end().to_string());
        lines.push(format!(
            "{speed} speed, active speed-control mode, and target, and with the signal \
             set, how far to the exit."
        ));
        lines.push(format!("{speed_limit} posted speed limit."));
        lines.push(format!(
            "{grade} the grade under the wheels, whether the truck is holding it, and \
             the next grade ahead."
        ));
        lines.push(format!("{status} status menu."));
        lines.push(format!("{fuel} fuel."));
        lines.push(format!("{reefer} reefer on or off. {apu} APU on or off."));
        lines.push(format!(
            "{clock} clock, deadline, and the hours limit that comes first."
        ));
        lines.push(format!("{hos_wheel} time at the wheel so far."));
        lines.push(format!("{hos_break} when your 30 minute break is due."));
        lines.push(format!(
            "{hos_drive} what ends this shift and where you can legally stop before it."
        ));
        lines.push(format!(
            "{route} progress, distance left, and where you are."
        ));
        lines.push(format!(
            "{place_state} the state, {place_road} the road, {place_town} the town or \
             the nearest one, {place_direction} the direction, {place_county} the county or, \
             in Canada, the regional district or municipality."
        ));
        lines.push("The keypad numbers work the same way.".to_string());
        lines.push(format!("{weather} weather."));
        lines.push(format!(
            "{lane} lane position and whether the lane beside you is open."
        ));
        lines.push(format!(
            "{lane_locator} turns the lane locator on and off: a soft tock once a beat, \
             panned to where you sit in your lane, on lane keeping partial or off."
        ));
        lines.push(format!(
            "{mirror_left} and {mirror_right} check the left or right mirror and blind spot, \
             briefly focusing traffic audio on that side."
        ));
        lines.push(format!(
            "{last_announcement} repeats the last driving announcement."
        ));
        lines.push(format!(
            "{cb} repeats the last CB chatter, with the distance as it is now."
        ));
        lines.push(
            "Comma repeats what was just said and keeps stepping back. Period moves \
             forward again."
                .to_string(),
        );
        lines.push(
            "Control with Comma or Period jumps to the oldest or newest message.".to_string(),
        );
        lines.push(
            "The bracket keys switch between all messages, general messages, and driving \
             events."
                .to_string(),
        );
        lines.push("Control C copies the message you are on.".to_string());
        lines.push(format!("{copy_last} copies the last thing the game said."));
        lines.push(format!(
            "{upcoming} reads what is coming up: your signaled exit, the light or stop \
             sign at the end of the ramp, the next lower speed limit, the next stop, and \
             the next bend you need to slow for."
        ));
        lines.push(
            "Bends you need to slow for are called before they arrive, for example Sharp \
             left, half a mile, advise 35."
                .to_string(),
        );
        lines.push(format!(
            "{safe_speed} gives one safe speed that includes the bend."
        ));
        lines.push(format!(
            "The {status} status menu includes a Driver apps tablet for navigation, \
             weather, traffic, truck stops, road chatter, and ELD."
        ));
        lines.push("Left or Right Control stops the driving event voice.".to_string());
        lines.push(format!(
            "{left} and {right} steer unless lane keeping is on full."
        ));
        lines.push("Steer across the lane line to change lanes.".to_string());
        lines.push(format!("On full, tap {left} or {right}."));
        lines.push(format!(
            "Hold {straighten} to point the truck straight down the road."
        ));
        lines.push("Your place in the lane stays yours to correct.".to_string());
        lines.push("Exits leave from the right lane.".to_string());
        lines.push(
            "Change lanes or brake means something in your lane: take the open lane it \
             names, or slow to 30 and take it. Rockfall or a stopped car needs a stop. \
             Tire debris is driven over. Nothing brakes for it."
                .to_string(),
        );
        lines.push(format!(
            "While rolling, {rest} plans the next stop for what you choose: fuel, a break, \
             sleep, fuel and sleep, or food."
        ));
        lines.push(format!("{exit} signals for its exit."));
        lines.push(format!(
            "Stopped at a route stop, {rest} opens its menu: fuel, break, sleep, \
             inspect, roadside assistance, or save where available."
        ));
        lines.push(format!(
            "Fully stopped away from route points, {rest} offers emergency \
             sleep on the shoulder."
        ));
        lines.push(format!("{horn} horn."));
        lines.push(format!(
            "{window} lowers or raises the driver window, {fan} steps the fan, \
             {climate} switches heat and air conditioning."
        ));
        lines.push(format!("{wipers} wipers."));
        lines.push(format!("{engine_brake} engine brake."));
        lines.push(format!(
            "On an automatic it manages its own stage, and {jake1}, {jake2}, {jake3} take \
             manual control."
        ));
        lines.push(format!(
            "{auto_jake} chooses whether {engine_brake} runs the automatic mode."
        ));
        lines.push(format!(
            "{transmission_mode} switches between automatic and manual shifting."
        ));
        lines.push("Escape pause menu.".to_string());
        lines.push("F2 lists every driving command by name.".to_string());
        lines.push("Shift F1 names what each key does.".to_string());
        if !self.trip.truck.transmission.automatic {
            let shift_up = n(Action::ShiftUp);
            let shift_down = n(Action::ShiftDown);
            let reverse = n(Action::Reverse);
            let neutral = n(Action::Neutral);
            lines.push(format!(
                "Hold either Shift key for the clutch, then {shift_up} to shift up or {shift_down} \
                 to shift down, {reverse} for reverse, {neutral} for neutral."
            ));
        }
        lines.push(
            "Any of these keys can be moved under Settings, Gameplay, Controls, \
             Keyboard shortcuts."
                .to_string(),
        );
        ctx.say(&sentences(&lines));
    }

    /// `_speak_controller_help()`: controller layout help, spoken from the
    /// Back button or F1 on a pad. Buttons come from the player's own table.
    pub fn speak_controller_help(&mut self, ctx: &mut GameContext) {
        let n = |action: Action| ctx.pad_name(action);
        let c = |action: Action| capitalized(&ctx.pad_name(action));
        let manual = !self.trip.truck.transmission.automatic;
        // Each spoken sentence is one whole literal, so a catalog can
        // translate it as a unit. Sentences are joined with a space.
        let mut lines: Vec<String> = vec![
            "Right trigger is the gas, left trigger the brake.".to_string(),
            "The left trigger fully in is the hardest stop.".to_string(),
            "The left stick steers.".to_string(),
            "With lane keeping on full, pushing it left or right changes one lane.".to_string(),
        ];
        if ctx.settings.toggle_pedals {
            lines.push(
                "Pull and release a trigger to latch the pedal; pull again to release it."
                    .to_string(),
            );
        }
        if manual {
            let shift_down = n(Action::ShiftDown);
            let shift_up_cap = c(Action::ShiftUp);
            lines.push(if ctx.settings.left_bumper_layer {
                "Hold the right bumper for the clutch.".to_string()
            } else {
                "Hold the left bumper for the clutch.".to_string()
            });
            lines.push(format!(
                "{shift_up_cap} shifts up a gear, {shift_down} shifts down."
            ));
        } else if !ctx.settings.toggle_pedals {
            lines.push(
                "In automatic, stop, let the left \
                 trigger return to neutral, then press and hold it again to reverse."
                    .to_string(),
            );
            lines.push(
                "While reversing, stop with the right trigger, release, then press it \
                 again for forward."
                    .to_string(),
            );
            lines.push("A brake held through a stop keeps the truck stopped.".to_string());
        }
        if ctx.settings.toggle_pedals {
            lines.push(TOGGLE_DIRECTION_HELP.to_string());
        }
        let cruise = n(Action::Cruise);
        let cruise_cap = c(Action::Cruise);
        let cruise_down = c(Action::CruiseDown);
        let cruise_up = n(Action::CruiseUp);
        let take_exit = c(Action::TakeExit);
        let route = c(Action::Route);
        let weather = n(Action::Weather);
        let clock = n(Action::Clock);
        let speed = c(Action::Speed);
        let horn = c(Action::Horn);
        let engine_brake = n(Action::EngineBrake);
        let engine = c(Action::Engine);
        let fuel_cap = c(Action::Fuel);
        let reefer = n(Action::Reefer);
        let apu = n(Action::Apu);
        let speed_limit_cap = c(Action::SpeedLimit);
        let parking_brake_cap = c(Action::ParkingBrake);
        let rest = n(Action::Rest);
        let status = c(Action::Status);
        let tune_prev = c(Action::RadioTunePrev);
        let tune_next = n(Action::RadioTuneNext);
        let volume_down = c(Action::RadioVolumeDown);
        let volume_up = n(Action::RadioVolumeUp);
        let category_prev = c(Action::RadioCategoryPrev);
        let category_next = n(Action::RadioCategoryNext);
        let radio = c(Action::Radio);
        let favorite = n(Action::RadioFavorite);
        let radio_status = n(Action::RadioStatus);
        let now_playing = n(Action::RadioNowPlaying);
        lines.push(format!(
            "{cruise_cap} starts cruise. It follows traffic on open roads \
             and holds the limit in low-speed zones."
        ));
        lines.push(format!(
            "{cruise_down} or {cruise_up} change the cruise speed by five."
        ));
        lines.push(
            "It pauses through the planned pickup and resumes once the loaded truck is \
             rolling."
                .to_string(),
        );
        lines.push(format!(
            "Parked with the parking brake set, {cruise} runs the engine at a fast idle."
        ));
        lines.push(format!(
            "{take_exit} signals for the next announced exit, or a pull-over when a \
             trooper signals you to pull over."
        ));
        lines.push(format!(
            "{route} reads your route and current location, {weather} the weather, \
             {clock} the clock with your full hours of service."
        ));
        lines.push(format!("{speed} speaks your speed."));
        lines.push(format!(
            "{horn} sounds the horn, {engine_brake} the engine brake."
        ));
        lines.push(format!(
            "{engine} starts or stops the engine, {reefer} the reefer, and {apu} the APU."
        ));
        lines.push(format!("{fuel_cap} reads fuel."));
        lines.push(format!(
            "{speed_limit_cap} reads the posted speed limit and how far over you are."
        ));
        lines.push(format!(
            "{parking_brake_cap} sets or releases the parking brake."
        ));
        lines.push(format!(
            "While rolling, {rest} plans a stop for fuel, a break, sleep or food."
        ));
        lines.push("Stopped at a stop, it opens that stop's actions.".to_string());
        lines.push(
            "Away from route points while fully stopped, it opens emergency shoulder sleep."
                .to_string(),
        );
        lines.push(format!(
            "{status} opens the status menu, which also lists every driving command."
        ));
        lines.push("Hold Back and press Start to hear what each button does.".to_string());
        lines.push(format!(
            "{tune_prev} tunes to the previous station and {tune_next} to the next."
        ));
        lines.push(format!(
            "{volume_down} and {volume_up} lower and raise the radio volume."
        ));
        lines.push(format!(
            "{category_prev} or {category_next} changes the radio category."
        ));
        lines.push(format!(
            "{radio} turns the radio on or off, {favorite} saves or removes a favorite, \
             {radio_status} reads radio status including whether the station is a favorite, \
             and {now_playing} says what is playing."
        ));
        lines.push("Start pauses and unpauses.".to_string());
        lines.push(
            "The Back button stops the driving voice while it is speaking. When nothing \
             is being said, it repeats this help."
                .to_string(),
        );
        lines.push(self.objective_help(ctx).trim_end().to_string());
        lines.push(
            "Any of these buttons can be moved under Settings, Gameplay, Controls, \
             Controller buttons."
                .to_string(),
        );
        ctx.say(&sentences(&lines));
    }
}

impl DrivingState {
    /// The touch-screen layout, from the player's own touch bindings. A
    /// sentence about a gesture that was fixed is read while the gesture
    /// runs its default; once it moves, the row list below names it.
    pub fn speak_touch_help(&mut self, ctx: &mut GameContext) {
        use crate::bindings::{PairWords, TouchForm};
        use crate::touch::Gesture as G;
        let at = |gestures: &[G]| {
            gestures
                .iter()
                .all(|gesture| ctx.bindings.touch_row_at_default(*gesture))
        };
        // The core rule comes first; everything after it is an example.
        let mut text = String::new();
        if ctx.settings.toggle_pedals {
            text.push_str("Start the gas or brake gesture, then lift. Repeat the gesture to release the pedal. ");
            text.push_str(TOGGLE_DIRECTION_HELP);
            text.push(' ');
        } else if at(&[G::HoldUpperBegan, G::HoldLowerBegan, G::DeepSwipeDownBegan]) {
            text.push_str(
                "A flick is one step. A swipe and hold is continuous. Everything works anywhere \
                 on the screen. Swipe up and hold for gas. Lift to coast. Swipe down and hold to \
                 brake. Swipe down three times as deep for the emergency brake. Stopped, that \
                 sets the parking brake, and gas releases it. ",
            );
        } else {
            text.push_str(
                "A flick is one step. A swipe and hold is continuous. Everything works anywhere \
                 on the screen. ",
            );
            if at(&[G::HoldUpperBegan]) {
                text.push_str("Swipe up and hold for gas. Lift to coast. ");
            }
            if at(&[G::HoldLowerBegan]) {
                text.push_str("Swipe down and hold to brake. ");
            }
            if at(&[G::DeepSwipeDownBegan]) {
                text.push_str(
                    "Swipe down three times as deep for the emergency brake. Stopped, that sets \
                     the parking brake, and gas releases it. ",
                );
            }
        }
        let lane_full = ctx.settings.lane_is_automated();
        let tilt = crate::app::tilt::wanted(&ctx.settings);
        let flicks = ctx.bindings.lane_change_words(TouchForm::Opening);
        let holds = ctx.bindings.steer_hold_words(TouchForm::Mid);
        // With tilt on, the flicks are not the only lane control any more.
        match (&flicks, &holds, lane_full, tilt) {
            (PairWords::Default, _, true, false) => text.push_str(
                "Flick left or right to change lanes. With lane keeping on full, flicks are the \
                 only lane control. ",
            ),
            (PairWords::Default, _, true, true) => {
                text.push_str("Flick left or right to change lanes. ")
            }
            (PairWords::Default, PairWords::Default, false, _) => text.push_str(
                "Flick left or right to change lanes, or swipe left or right and hold to steer. ",
            ),
            _ => {
                if let PairWords::Moved(lanes) = &flicks {
                    text.push_str(&format!("{lanes}. "));
                } else if flicks == PairWords::Default {
                    text.push_str("Flick left or right to change lanes. ");
                }
                if !lane_full {
                    match &holds {
                        PairWords::Moved(steer) => {
                            text.push_str(&ff_core::speech_text::sentence_start(steer));
                            text.push_str(". ");
                        }
                        PairWords::Default => {
                            text.push_str("Swipe left or right and hold to steer. ")
                        }
                        PairWords::Missing => {}
                    }
                }
            }
        }
        if tilt {
            text.push_str(if lane_full {
                "Tilt the phone left or right to change one lane, and bring it back level \
                 before the next. "
            } else {
                "Tilt the phone left or right to steer. "
            });
        }
        let fixed = [
            G::StillHoldBegan,
            G::SwipeUp,
            G::DoubleTap,
            G::TwoFingerTap,
            G::RotateRight,
            G::RotateLeft,
            G::HornHoldBegan,
        ];
        if at(&fixed) {
            text.push_str(
                "Hold one finger still for half a second to straighten the wheel. With cruise \
                 off, flick up to turn it on. Double tap to take an exit, pull over, or confirm \
                 arrival at a gate. Tap with two fingers to stop speech. Turn two fingers right \
                 to start the engine, and left to stop it once the truck has stopped. \
                 Hold two fingers for the horn. While holding a pedal, a second finger's flicks \
                 and holds work the same way. ",
            );
        } else {
            let sentences: [(&[G], &str); 7] = [
                (
                    &[G::StillHoldBegan],
                    "Hold one finger still for half a second to straighten the wheel. ",
                ),
                (&[G::SwipeUp], "With cruise off, flick up to turn it on. "),
                (
                    &[G::DoubleTap],
                    "Double tap to take an exit, pull over, or confirm arrival at a gate. ",
                ),
                (&[G::TwoFingerTap], "Tap with two fingers to stop speech. "),
                (
                    &[G::RotateRight, G::RotateLeft],
                    "Turn two fingers right to start the engine, and left to stop it once the \
                     truck has stopped. ",
                ),
                (&[G::HornHoldBegan], "Hold two fingers for the horn. "),
                (
                    &[],
                    "While holding a pedal, a second finger's flicks and holds work the same \
                     way. ",
                ),
            ];
            for (gestures, sentence) in sentences {
                if at(gestures) {
                    text.push_str(sentence);
                } else if gestures == [G::RotateRight, G::RotateLeft] {
                    // One turn still at its default keeps its own sentence.
                    if at(&[G::RotateRight]) {
                        text.push_str("Turn two fingers right to start the engine. ");
                    } else if at(&[G::RotateLeft]) {
                        text.push_str(
                            "Turn two fingers left to stop the engine once the truck has \
                             stopped. ",
                        );
                    }
                }
            }
        }
        if at(&[G::TwoFingerSwipeLeft, G::TwoFingerSwipeRight]) {
            text.push_str(
                "When the engine is off, you can also flick left or right with two fingers to \
                 start it. ",
            );
        }
        for row in crate::bindings::touch_rows() {
            let Some(command) = ctx.bindings.touch_command(row.gesture) else {
                continue;
            };
            let gesture = row.gesture;
            let name = ctx.bindings.row_name(row);
            use crate::bindings::{Action, TouchCommand};
            // A gesture the sentences above describe is listed only once
            // it is moved. An automatic picks its own gears, and with lane
            // keeping on full the flicks above are the lane control, so
            // neither has its second-finger rows read here.
            let skip = match command {
                _ if row.was_fixed && command == row.default => true,
                TouchCommand::Nothing => true,
                TouchCommand::Action(Action::ShiftUp | Action::ShiftDown) => {
                    self.trip.truck.transmission.automatic
                }
                TouchCommand::Action(Action::SteerLeft | Action::SteerRight) => {
                    lane_full && crate::bindings::touch_second_finger(gesture)
                }
                _ => false,
            };
            if !skip {
                text.push_str(&format!("{name}: {}. ", command.label()));
            }
        }
        let shifts = [
            G::UpperHoldSwipeUp,
            G::UpperHoldSwipeDown,
            G::LowerHoldSwipeUp,
            G::LowerHoldSwipeDown,
        ];
        if !self.trip.truck.transmission.automatic && at(&shifts) {
            text.push_str(
                "In a manual, hold a pedal and flick up or down with a second finger to \
                 shift. The flick works the clutch. Slowing in a tall gear takes neutral, \
                 and a flick up from neutral takes the gear that fits your speed. ",
            );
        } else if !self.trip.truck.transmission.automatic {
            text.push_str(
                "In a manual, the shift works the clutch. Slowing in a tall gear takes \
                 neutral, and a shift up from neutral takes the gear that fits your speed. ",
            );
        }
        let reviews = [
            G::TwoFingerSwipeDown,
            G::TwoFingerSwipeUp,
            G::TwoFingerSwipeLeft,
            G::TwoFingerSwipeRight,
            G::ThreeFingerSwipeLeft,
            G::ThreeFingerSwipeRight,
        ];
        if at(&reviews) && at(&[G::ThreeFingerTap]) {
            text.push_str(
                "A two-finger flick down pauses, a two-finger flick up is this help, two-finger \
                 flicks left and right review messages, and three-finger flicks left and right \
                 tune the radio. A three-finger tap lists the driving commands in groups, Status \
                 menu first. Flick to one and double tap to run it or open its group. ",
            );
        } else if at(&reviews) {
            text.push_str(
                "A two-finger flick down pauses, a two-finger flick up is this help, two-finger \
                 flicks left and right review messages, and three-finger flicks left and right \
                 tune the radio. ",
            );
        } else if at(&[G::ThreeFingerTap]) {
            text.push_str(
                "A three-finger tap lists the driving commands in groups, Status menu first. \
                 Flick to one and double tap to run it or open its group. ",
            );
        }
        text.push_str(&self.objective_help(ctx));
        text.push_str("Gestures can be moved in Settings, Gameplay, Controls, Touch gestures.");
        ctx.say(&text);
    }
}

/// "the A button" at the start of a sentence.
fn capitalized(phrase: &str) -> String {
    let mut chars = phrase.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// The help's sentences joined with spaces, each opening with a capital: a
/// key name leads some ("the Left arrow and the Right arrow steer"), and a
/// sentence that starts lowercase is neither good English nor found as its
/// own sentence by a translation.
fn sentences(lines: &[String]) -> String {
    lines
        .iter()
        .map(|line| {
            let mut chars = line.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => String::new(),
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}
