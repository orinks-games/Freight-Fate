//! How to play on touch, once the player has moved a driving gesture.
//!
//! The touch lines in [`super::main_menu_help_phone`] keep their words for
//! the default layout, because the tests and translations pin them. Each
//! line that names a driving gesture has a template here, read in its
//! place while a command the template names runs on another gesture.
//!
//! A template names gestures by placeholder:
//!
//! - `{{do:id}}`: the gesture that runs the command, as an instruction
//!   ("Double tap", or "double tap" inside a sentence).
//! - `{{a:id}}`: the same as a noun ("a double tap").
//! - `{{list}}`: the driving command list by the gesture that opens it
//!   ("the three-finger tap list").
//! - `{{lanes}}`: the lane changes ("Tap with two fingers to change lanes
//!   left, or ...").
//! - `{{steer}}`: the steering holds, the same way.
//!
//! An id is a [`TouchCommand`] id: an action's (`take_exit`,
//! `accelerate`) or one of the touch commands' own (`answer_road`,
//! `start_engine`). Menu gestures are not here; they keep their words.

use crate::bindings::{KeyBindings, PairWords, TouchCommand, TouchForm};
use ff_core::speech_text::sentence_start;

pub(super) const COMMAND_LIST_TOUCH_TEMPLATE: &str =
    "Everything else is on {{list}}. {{do:command_list}}, flick to a command, and double tap to run it.";

/// `(today's line, the template read once a gesture it names has moved)`.
pub(super) static MOVED_LINES: &[(&str, &str)] = &[
    // Starting and stopping the truck.
    (
        "Turn two fingers right to start the engine. Turn them left to stop it once the truck has stopped.",
        "{{do:start_engine}} to start the engine. {{do:stop_engine}} to stop it once the truck has stopped.",
    ),
    (
        "Wait for air pressure to reach 100 psi, then swipe up and hold to release the parking brake. Repeated hard braking uses air.",
        "Wait for air pressure to reach 100 psi, then {{do:accelerate}} to release the parking brake. Repeated hard braking uses air.",
    ),
    (
        "Swipe up and hold to accelerate. Lift to coast. Swipe down and hold to brake.",
        "{{do:accelerate}} to accelerate. Lift to coast. {{do:brake}} to brake.",
    ),
    (
        "A deep swipe down, about three flicks long, is the hardest stop. Under one mile per hour it sets the parking brake.",
        "{{a:emergency_brake}} is the hardest stop. Under one mile per hour it sets the parking brake.",
    ),
    (
        "In automatic, stop fully, lift, then swipe down and hold again to reverse. A quick swipe or a brake held through the stop keeps the truck stopped.",
        "In automatic, stop fully, lift, then {{do:brake}} again to reverse. A quick swipe or a brake held through the stop keeps the truck stopped.",
    ),
    (
        "While reversing, stop with a swipe up and hold, lift, then swipe up and hold again for forward.",
        "While reversing, stop with {{a:accelerate}}, lift, then {{do:accelerate}} again for forward.",
    ),
    (
        "With Latching brake on, brake briefly, then swipe down and hold again for half a second. A click and announcement confirm the latch.",
        "With Latching brake on, brake briefly, then {{do:brake}} again for half a second. A click and announcement confirm the latch.",
    ),
    (
        "In a manual, hold a pedal and flick up or down with a second finger to shift. The flick works the clutch.",
        "In a manual, {{do:shift_up}} to shift up, and {{do:shift_down}} to shift down. The shift works the clutch.",
    ),
    (
        "Slowing in a tall gear takes neutral. A flick up from neutral takes the gear that fits your speed.",
        "Slowing in a tall gear takes neutral. {{a:shift_up}} from neutral takes the gear that fits your speed.",
    ),
    (
        "Neutral, Reverse, and Automatic or manual shifting are under Gears and engine brake on the three-finger tap list.",
        "Neutral, Reverse, and Automatic or manual shifting are under Gears and engine brake on {{list}}.",
    ),
    (
        "Hold two fingers to sound the horn.",
        "{{do:horn}} to sound the horn.",
    ),
    // Cruise and hills.
    (
        "Engine brake stage 1, 2 and 3, and Automatic engine brake on or off, are under Gears and engine brake on the three-finger tap list.",
        "Engine brake stage 1, 2 and 3, and Automatic engine brake on or off, are under Gears and engine brake on {{list}}.",
    ),
    // Driving gestures.
    (
        "Double tap to signal for an announced exit or cancel the signal.",
        "{{do:take_exit}} to signal for an announced exit or cancel the signal.",
    ),
    (
        "Everything else is on the three-finger tap list. Tap with three fingers, flick to a command, and double tap to run it.",
        COMMAND_LIST_TOUCH_TEMPLATE,
    ),
    (
        "Tap with two fingers to stop the driving event voice. Flick down with two fingers to pause. Flick up with two fingers for the wheel's help.",
        "{{do:stop_speech}} to stop the driving event voice. {{do:pause}} to pause. {{do:help}} for the wheel's help.",
    ),
    (
        "Flick left or right with two fingers to review messages. Flick left or right with three fingers to tune the radio.",
        "{{do:previous_message}} for the previous message, and {{do:next_message}} for the next. {{do:radio_tune_prev}} to tune back, and {{do:radio_tune_next}} to tune forward.",
    ),
    // Steering and curves.
    (
        "Full lane keeping centers the truck, follows bends, and takes route exits including the destination. Flick left or right to change one lane.",
        "Full lane keeping centers the truck, follows bends, and takes route exits including the destination. {{lanes}}.",
    ),
    (
        "Partial follows bends with gentle drift. Off leaves steering to you unless curve assistance is enabled. Swipe left or right and hold to steer.",
        "Partial follows bends with gentle drift. Off leaves steering to you unless curve assistance is enabled. {{steer}}.",
    ),
    (
        "With partial or off, hold the swipe across the lane line to change lanes. A flick changes one lane with any lane keeping.",
        "With partial or off, keep steering across the lane line to change lanes. With any lane keeping, {{lanes}}.",
    ),
    (
        "Hold one finger still for half a second to straighten the wheel. Your position within the lane remains yours to correct.",
        "{{do:straighten}} to straighten the wheel. Your position within the lane remains yours to correct.",
    ),
    (
        "Lane locator, under Road and stops on the three-finger tap list, is a soft tock that follows your place in the lane, with lane keeping partial or off.",
        "Lane locator, under Road and stops on {{list}}, is a soft tock that follows your place in the lane, with lane keeping partial or off.",
    ),
    // Exits, ramps, and arrival.
    (
        "While rolling, Rest stop asks what the stop is for: fuel, a break, sleep, fuel and sleep, or food. It is under Road and stops on the three-finger tap list.",
        "While rolling, Rest stop asks what the stop is for: fuel, a break, sleep, fuel and sleep, or food. It is under Road and stops on {{list}}.",
    ),
    (
        "Planning a stop does not signal for it. Double tap to signal for the announced exit or cancel the signal.",
        "Planning a stop does not signal for it. {{do:take_exit}} to signal for the announced exit or cancel the signal.",
    ),
    (
        "Follow the local street and yard guidance, stop at the gate, then double tap to confirm arrival. At the receiver choose Dock and deliver.",
        "Follow the local street and yard guidance, stop at the gate, then {{do:answer_road}} to confirm arrival. At the receiver choose Dock and deliver.",
    ),
    (
        "Fully stopped at a route stop, double tap to open its services. Fully stopped elsewhere, Rest stop on the list offers emergency sleep on the shoulder. A nearby stop always comes first.",
        "Fully stopped at a route stop, {{do:answer_road}} to open its services. Fully stopped elsewhere, Rest stop on the list offers emergency sleep on the shoulder. A nearby stop always comes first.",
    ),
    // Traffic, weather, and enforcement.
    (
        "Nearby vehicles merge, slow, pass, and queue. Lane position, under Road and stops on the three-finger tap list, tells you which neighboring lanes are available. Check before changing lanes or returning after a pass.",
        "Nearby vehicles merge, slow, pass, and queue. Lane position, under Road and stops on {{list}}, tells you which neighboring lanes are available. Check before changing lanes or returning after a pass.",
    ),
    (
        "When a trooper signals you, double tap and brake to a stop for a license and logbook check. Ignoring the lights escalates to a forced stop or pursuit.",
        "When a trooper signals you, {{do:take_exit}} and brake to a stop for a license and logbook check. Ignoring the lights escalates to a forced stop or pursuit.",
    ),
    (
        "At an open scale, slow into its lane and double tap to signal. Stop on the scale, then double tap again to check in.",
        "At an open scale, slow into its lane and {{do:take_exit}} to signal. Stop on the scale, then {{do:answer_road}} again to check in.",
    ),
    // Hours, fatigue, and rest stops.
    (
        "Time at the wheel, When the break is due, and What ends this shift are under Hours and clock on the three-finger tap list. Check again as traffic or weather changes.",
        "Time at the wheel, When the break is due, and What ends this shift are under Hours and clock on {{list}}. Check again as traffic or weather changes.",
    ),
    // Driver apps.
    (
        "Open driving status with a three-finger tap, then a double tap, and choose Driver apps.",
        "Open driving status with {{a:status}}, and choose Driver apps.",
    ),
    (
        "Road chatter gives informal driver reports that may be stale. With hours enforcement off, there are no enforcement reports. Repeat the last CB chatter, under Radio and CB on the three-finger tap list, repeats the last chatter with its distance updated.",
        "Road chatter gives informal driver reports that may be stale. With hours enforcement off, there are no enforcement reports. Repeat the last CB chatter, under Radio and CB on {{list}}, repeats the last chatter with its distance updated.",
    ),
    // Common questions.
    (
        "Why did I get a citation at a weigh station? When an open weigh station is called, every truck must pull in. Double tap to signal, stop on the scale, then double tap again to check in.",
        "Why did I get a citation at a weigh station? When an open weigh station is called, every truck must pull in. {{do:take_exit}} to signal, stop on the scale, then {{do:answer_road}} again to check in.",
    ),
    (
        "Why is the limit 55 on a fast highway? Some states hold trucks below the car limit. Posted speed limit, under Speed and cruise on the three-finger tap list, names the state when it does.",
        "Why is the limit 55 on a fast highway? Some states hold trucks below the car limit. Posted speed limit, under Speed and cruise on {{list}}, names the state when it does.",
    ),
    (
        "How do I change stations? With the engine running, a three-finger flick right or left tunes. {{do:radio}} to switch the radio on or off.",
        "How do I change stations? With the engine running, {{a:radio_tune_next}} tunes forward, and {{a:radio_tune_prev}} tunes back. {{do:radio}} to switch the radio on or off.",
    ),
    (
        "Can I hear a weather warning again? With live weather on, the Weather app under Driver apps lists active alerts. A two-finger flick left also steps back through recent messages.",
        "Can I hear a weather warning again? With live weather on, the Weather app under Driver apps lists active alerts. {{a:previous_message}} also steps back through recent messages.",
    ),
    // The radio page, from the phone lines.
    (
        "The radio plays while the engine runs. {{do:radio}} to switch it on or off. A three-finger flick right tunes forward, and a three-finger flick left tunes backward.",
        "The radio plays while the engine runs. {{do:radio}} to switch it on or off. {{a:radio_tune_next}} tunes forward, and {{a:radio_tune_prev}} tunes backward.",
    ),
    (
        "Radio and CB on the three-finger tap list saves favorites and changes the radio volume and category. Categories include route music, Freight Fate stations, favorites, and broadcast or web stations.",
        "Radio and CB on {{list}} saves favorites and changes the radio volume and category. Categories include route music, Freight Fate stations, favorites, and broadcast or web stations.",
    ),
];

/// One placeholder of a template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token {
    Do(TouchCommand),
    Noun(TouchCommand),
    List,
    Lanes,
    Steer,
}

impl Token {
    fn parse(token: &str) -> Option<Token> {
        Some(match token {
            "list" => Token::List,
            "lanes" => Token::Lanes,
            "steer" => Token::Steer,
            _ => match token.split_once(':')? {
                ("do", id) => Token::Do(TouchCommand::from_id(id)?),
                ("a", id) => Token::Noun(TouchCommand::from_id(id)?),
                _ => return None,
            },
        })
    }

    /// The token's words for `b`'s layout; `opens` when it starts a
    /// sentence. `None` when nothing reaches what it names.
    fn words(self, b: &KeyBindings, opens: bool) -> Option<String> {
        let form = if opens {
            TouchForm::Opening
        } else {
            TouchForm::Mid
        };
        let pair = |words: PairWords, default: &str| match words {
            PairWords::Moved(text) => Some(text),
            PairWords::Default => Some(default.to_string()),
            PairWords::Missing => None,
        };
        let text = match self {
            Token::Do(command) => b.touch_words_anywhere(command, form)?,
            Token::Noun(command) => b.touch_words(command, TouchForm::Noun)?,
            Token::List => b.touch_list_name()?,
            Token::Lanes => pair(
                b.lane_change_words(form),
                "flick left or right to change lanes",
            )?,
            Token::Steer => pair(
                b.steer_hold_words(form),
                "swipe left or right and hold to steer",
            )?,
        };
        Some(if opens { sentence_start(&text) } else { text })
    }

    /// Whether the token reads as the default layout has it.
    fn at_default(self, b: &KeyBindings) -> bool {
        match self {
            Token::Do(command) | Token::Noun(command) => b.touch_at_default(&[command]),
            Token::List => b.touch_at_default(&[TouchCommand::CommandList]),
            Token::Lanes => b.lane_change_words(TouchForm::Opening) == PairWords::Default,
            Token::Steer => b.steer_hold_words(TouchForm::Opening) == PairWords::Default,
        }
    }
}

/// The template's tokens, in order; `None` for a token it cannot read.
fn tokens(template: &str) -> Vec<Option<Token>> {
    let mut out = Vec::new();
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        let Some(len) = rest[start..].find("}}") else {
            break;
        };
        out.push(Token::parse(&rest[start + 2..start + len]));
        rest = &rest[start + len + 2..];
    }
    out
}

/// The line How to play reads on touch in place of `line`: its template
/// once a gesture the template names has moved, else `line` itself.
pub(super) fn touch_line(b: &KeyBindings, line: &'static str) -> &'static str {
    let Some((_, template)) = MOVED_LINES.iter().find(|(today, _)| *today == line) else {
        return line;
    };
    let moved = tokens(template)
        .into_iter()
        .flatten()
        .any(|token| !token.at_default(b));
    if moved {
        template
    } else {
        line
    }
}

/// Fill a template's touch placeholders for `b`'s layout. `None` when one
/// names a command nothing reaches: the line is left out. A placeholder
/// this module does not know (`{{radio}}`) is left for the manual's own
/// renderer.
pub(super) fn render_touch(b: &KeyBindings, template: &str) -> Option<String> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        let Some(len) = rest[start..].find("}}") else {
            break;
        };
        out.push_str(&rest[..start]);
        let raw = &rest[start + 2..start + len];
        match Token::parse(raw) {
            Some(token) => {
                let before = out.trim_end();
                let opens = before.is_empty() || before.ends_with(['.', '?', '!']);
                out.push_str(&token.words(b, opens)?);
            }
            None => {
                out.push_str("{{");
                out.push_str(raw);
                out.push_str("}}");
            }
        }
        rest = &rest[start + len + 2..];
    }
    out.push_str(rest);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::super::main_menu_help::HELP_PAGES;
    use super::super::main_menu_help_phone::{PHONE_LINES, TOUCH_PAGES};
    use super::*;
    use crate::bindings::Action;
    use crate::touch::Gesture;

    fn touch_lines() -> Vec<&'static str> {
        let pages = TOUCH_PAGES
            .iter()
            .flat_map(|(_, _, lines)| lines.iter().copied());
        let phone = PHONE_LINES.iter().filter_map(|(_, _, touch)| *touch);
        pages.chain(phone).collect()
    }

    /// A template keyed on a line How to play no longer has would never be
    /// read.
    #[test]
    fn every_template_replaces_a_touch_line() {
        let lines = touch_lines();
        for (today, template) in MOVED_LINES {
            assert!(lines.contains(today), "no touch line reads: {today}");
            for token in tokens(template) {
                assert!(token.is_some(), "unreadable placeholder in: {template}");
            }
        }
        assert!(!HELP_PAGES.is_empty());
    }

    /// With the default layout, every page reads today's lines.
    #[test]
    fn the_default_layout_reads_every_line_as_it_was() {
        let b = KeyBindings::default();
        for line in touch_lines() {
            assert_eq!(touch_line(&b, line), line);
        }
    }

    /// A template whose words at the default layout are today's line
    /// differs from it only where a gesture has moved. Lines whose default
    /// words could not be rebuilt from the table are listed by hand.
    #[test]
    fn templates_read_as_today_at_the_default() {
        let b = KeyBindings::default();
        let reworded = [
            "Turn two fingers right to start the engine.",
            "A deep swipe down",
            "In a manual,",
            "Slowing in a tall gear",
            "Flick left or right with two fingers",
            "Full lane keeping",
            "Partial follows bends",
            "With partial or off,",
            "Open driving status",
            "How do I change stations?",
            "The radio plays",
        ];
        for (today, template) in MOVED_LINES {
            if reworded.iter().any(|start| today.starts_with(start)) {
                continue;
            }
            assert_eq!(
                render_touch(&b, template).as_deref(),
                Some(*today),
                "{template}"
            );
        }
    }

    /// With the road's answer on the three-finger flick up and gas and
    /// brake swapped, the pages name the moved gestures.
    #[test]
    fn a_moved_layout_names_the_moved_gestures() {
        let mut b = KeyBindings::default();
        b.set_touch_command(Gesture::DoubleTap, TouchCommand::Nothing);
        b.set_touch_command(Gesture::ThreeFingerSwipeUp, TouchCommand::AnswerRoad);
        b.set_touch_command(Gesture::HoldUpperBegan, TouchCommand::Action(Action::Brake));
        let line = "Swipe up and hold to accelerate. Lift to coast. Swipe down and hold to brake.";
        let template = touch_line(&b, line);
        assert_ne!(template, line);
        assert_eq!(
            render_touch(&b, template).as_deref(),
            Some("Swipe down and hold to accelerate. Lift to coast. Swipe up and hold to brake.")
        );
        let line = "Double tap to signal for an announced exit or cancel the signal.";
        assert_eq!(
            render_touch(&b, touch_line(&b, line)).as_deref(),
            Some(
                "Flick up with three fingers to signal for an announced exit or cancel the signal."
            )
        );
        let line = "At an open scale, slow into its lane and double tap to signal. Stop on the \
                    scale, then double tap again to check in.";
        assert_eq!(
            render_touch(&b, touch_line(&b, line)).as_deref(),
            Some(
                "At an open scale, slow into its lane and flick up with three fingers to \
                 signal. Stop on the scale, then flick up with three fingers again to check in."
            )
        );
    }

    /// A moved command list moves every "three-finger tap list".
    #[test]
    fn the_list_follows_its_gesture() {
        let mut b = KeyBindings::default();
        b.set_touch_command(Gesture::ThreeFingerTap, TouchCommand::Nothing);
        b.set_touch_command(Gesture::MagicTap, TouchCommand::CommandList);
        let line = "Neutral, Reverse, and Automatic or manual shifting are under Gears and \
                    engine brake on the three-finger tap list.";
        assert_eq!(
            render_touch(&b, touch_line(&b, line)).as_deref(),
            Some(
                "Neutral, Reverse, and Automatic or manual shifting are under Gears and \
                 engine brake on the two-finger double tap list."
            )
        );
    }

    /// A line naming a command nothing reaches is left out.
    #[test]
    fn a_command_nothing_reaches_leaves_its_line_out() {
        let mut b = KeyBindings::default();
        b.set_touch_command(Gesture::HornHoldBegan, TouchCommand::Nothing);
        let line = "Hold two fingers to sound the horn.";
        assert_eq!(render_touch(&b, touch_line(&b, line)), None);
    }
}
