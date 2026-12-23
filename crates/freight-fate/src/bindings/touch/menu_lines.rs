//! The words a menu line uses for a touch gesture, from the menu layer.
//!
//! A menu's touch help names its gestures in fixed text ("Double tap tunes
//! this station."). Those literals stay, because the tests and the
//! translations pin them. Each one that names a menu gesture has a template
//! in [`MENU_LINES`], read in its place once a command the template names
//! runs on another gesture. [`KeyBindings::menu_line`] makes the swap, and
//! the menu help, the row help and How to play all go through it.
//!
//! A template names gestures by placeholder:
//!
//! - `{{m:id}}`: the gesture that runs the menu command, as an instruction
//!   ("Double tap", or "double tap" inside a sentence).
//! - `{{ma:id}}`: the same as a noun ("a double tap").
//! - `{{mpair:a:b|today|tail a|tail b}}`: two commands a line names
//!   together. While both are where the default layout has them it reads
//!   `today`; once either moves, each is named on its own: "{a} {tail a},
//!   or {b} {tail b}", or "{a} or {b}" with no tails.
//! - `[[...]]`: a part the line drops when a command in it has no gesture.
//!
//! An id is a [`MenuCommand`] id. Next option, Previous option and Choose
//! always have a gesture, and Go back always has the two-finger scrub, so
//! only the other commands need `[[...]]`. A line whose instruction no
//! gesture reaches outside one reads as nothing, and is left out.
//!
//! Placeholders this module does not know (`{{do:id}}`, `{{list}}`) are
//! left as they are, for How to play's own renderer.

use std::borrow::Cow;
use std::sync::LazyLock;

use super::words::lower_first;
use super::{KeyBindings, MenuCommand, TouchForm};
use ff_core::speech_text::sentence_start;

/// The default layout, for telling a moved gesture from today's words.
static DEFAULTS: LazyLock<KeyBindings> = LazyLock::new(KeyBindings::default);

/// `(today's line, the template read once a gesture it names has moved)`.
pub(super) static MENU_LINES: &[(&str, &str)] = &[
    // Every menu.
    (
        "Flick right or left to move and double tap to choose. Flick down with two fingers to go back.",
        "{{mpair:next_option:previous_option|Flick right or left to move and|to move to the next option|to move to the previous one, and}} {{m:choose}} to choose. {{m:back}} to go back.",
    ),
    (
        "Flick right or left to read a line at a time, and double tap to repeat it. Flick down with two fingers to go back.",
        "{{mpair:next_option:previous_option|Flick right or left to read a line at a time|for the next line|for the previous one}}, and {{m:choose}} to repeat it. {{m:back}} to go back.",
    ),
    // The dispatch board and the stops.
    (
        "Flick right or left to review the lines, and flick up or down with three fingers to jump to the ends. Flick down with two fingers to return to the dispatch board.",
        "{{mpair:next_option:previous_option|Flick right or left to review the lines|for the next line|for the previous one}}[[, and {{mpair:first_option:last_option|flick up or down with three fingers to jump to the ends|for the first line|for the last}}]]. {{m:back}} to return to the dispatch board.",
    ),
    (
        "Flick right or left to review each line, and flick up or down with three fingers to jump to the first and last. Flick down with two fingers to return to the map.",
        "{{mpair:next_option:previous_option|Flick right or left to review each line|for the next line|for the previous one}}[[, and {{mpair:first_option:last_option|flick up or down with three fingers to jump to the first and last|for the first line|for the last}}]]. {{m:back}} to return to the map.",
    ),
    ("Double tap repeats this line.", "{{m:choose}} repeats this line."),
    (
        "Double tap accepts. Flick up with two fingers for job details, and tap with three fingers for the market.",
        "{{m:choose}} accepts.[[ {{m:help}} for job details]][[, and {{m:screen_summary}} for the market]].",
    ),
    (
        "Assigned load. Double tap accepts. Declining costs reputation and uses one of your declines, which refill at your next promotion. Flick up with two fingers for details.",
        "Assigned load. {{m:choose}} accepts. Declining costs reputation and uses one of your declines, which refill at your next promotion.[[ {{m:help}} for details.]]",
    ),
    (
        "Already rested. Double tap again to sleep anyway.",
        "Already rested. {{m:choose}} again to sleep anyway.",
    ),
    (
        "Double tap opens details, distance, estimated arrival, and stop planning.",
        "{{m:choose}} opens details, distance, estimated arrival, and stop planning.",
    ),
    // Rows that change a value.
    (
        "Flick up or down to change it.",
        "{{mpair:next_value:previous_value|Flick up or down to change it|for the next value|for the previous one}}.",
    ),
    (
        "Flick up or down to change the order of the categories and the achievements in each one.",
        "{{mpair:next_value:previous_value|Flick up or down||}} to change the order of the categories and the achievements in each one.",
    ),
    (
        "Flick up or down to change the order of this category only.",
        "{{mpair:next_value:previous_value|Flick up or down||}} to change the order of this category only.",
    ),
    (
        "Double tap to type a seed, a whole number. Flick up or down to roll a new one. Every synthesized piece changes with it.",
        "{{m:choose}} to type a seed, a whole number.[[ {{mpair:next_value:previous_value|Flick up or down||}} to roll a new one.]] Every synthesized piece changes with it.",
    ),
    (
        "Extra callouts between directions: parks, rivers, mountain passes, museums and billboards. Flick up to turn all on, or down to turn all off. The switches below pick each kind. Safety and navigation are never affected. Town names are the Place callouts row below.",
        "Extra callouts between directions: parks, rivers, mountain passes, museums and billboards.[[ {{mpair:next_value:previous_value|Flick up to turn all on, or down to turn all off|to turn all on|to turn all off}}.]] The switches below pick each kind. Safety and navigation are never affected. Town names are the Place callouts row below.",
    ),
    (
        "How far a swipe down travels before it becomes the emergency brake, or the parking brake when stopped. Practice gestures reads the length of each swipe down. Flick up or down to change it.",
        "How far a swipe down travels before it becomes the emergency brake, or the parking brake when stopped. Practice gestures reads the length of each swipe down.[[ {{mpair:next_value:previous_value|Flick up or down to change it|for the next value|for the previous one}}.]]",
    ),
    (
        "On, tilting the phone left or right steers, and the screen stops turning with the phone while you drive. With lane keeping on full, a tilt changes one lane. Swipes and flicks still steer. Flick up or down to change it.",
        "On, tilting the phone left or right steers, and the screen stops turning with the phone while you drive. With lane keeping on full, a tilt changes one lane. Swipes and flicks still steer.[[ {{mpair:next_value:previous_value|Flick up or down to change it|for the next value|for the previous one}}.]]",
    ),
    (
        "How far the phone tilts from level before it steers at all. A bigger number lets the phone shake or drift more without steering. Flick up or down to change it.",
        "How far the phone tilts from level before it steers at all. A bigger number lets the phone shake or drift more without steering.[[ {{mpair:next_value:previous_value|Flick up or down to change it|for the next value|for the previous one}}.]]",
    ),
    (
        "How far the phone tilts for full steering. A smaller number steers harder. Flick up or down to change it.",
        "How far the phone tilts for full steering. A smaller number steers harder.[[ {{mpair:next_value:previous_value|Flick up or down to change it|for the next value|for the previous one}}.]]",
    ),
    // Screens of their own.
    (
        "Double tap offers to delete this save.",
        "{{m:choose}} offers to delete this save.",
    ),
    (
        "Double tap offers to delete this save. It still works in Freight Fate 1.8.",
        "{{m:choose}} offers to delete this save. It still works in Freight Fate 1.8.",
    ),
    (
        "How to play, opened at the driving gestures page. Flick up or down to change pages, and right or left to read lines.",
        "How to play, opened at the driving gestures page.[[ {{mpair:next_value:previous_value|Flick up or down to change pages|for the next page|for the previous one}}]], and {{mpair:next_option:previous_option|right or left to read lines|for the next line|for the previous one}}.",
    ),
    (
        "Double tap opens restore choices for this career.",
        "{{m:choose}} opens restore choices for this career.",
    ),
    (
        "Every driver with a public profile, on duty or not, and when each was last on duty. Double tap a driver to read their profile. Viewing it shares nothing about you.",
        "Every driver with a public profile, on duty or not, and when each was last on duty. {{m:choose}} a driver to read their profile. Viewing it shares nothing about you.",
    ),
    (
        "Flick right or left to read one line at a time. Flick up for the next page and down for the previous one. Double tap reads the whole page, and a flick down with two fingers goes back.",
        "{{mpair:next_option:previous_option|Flick right or left to read one line at a time|for the next line|for the previous one}}.[[ {{mpair:next_value:previous_value|Flick up for the next page and down for the previous one|for the next page|for the previous one}}.]] {{m:choose}} reads the whole page, and {{ma:back}} goes back.",
    ),
    // Touch gestures in Settings.
    (
        "Double tap a gesture to choose the command it runs while driving.",
        "{{m:choose}} a gesture to choose the command it runs while driving.",
    ),
    (
        "Double tap a command to put it on the gesture, or a group to open it. Flick down with two fingers to keep the one it has.",
        "{{m:choose}} a command to put it on the gesture, or a group to open it. {{m:back}} to keep the one it has.",
    ),
    (
        "Double tap a gesture to choose the command it runs in menus.",
        "{{m:choose}} a gesture to choose the command it runs in menus.",
    ),
    (
        "Double tap a command to put it on the gesture. Flick down with two fingers to keep the one it has.",
        "{{m:choose}} a command to put it on the gesture. {{m:back}} to keep the one it has.",
    ),
    // The radio app.
    (
        "Now playing on the tuned station. Double tap asks again.",
        "Now playing on the tuned station. {{m:choose}} asks again.",
    ),
    (
        "Double tap switches the radio on or off.",
        "{{m:choose}} switches the radio on or off.",
    ),
    (
        "What is on the dial. Double tap repeats it.",
        "What is on the dial. {{m:choose}} repeats it.",
    ),
    (
        "Your saved stations. Double tap one to tune it.",
        "Your saved stations. {{m:choose}} one to tune it.",
    ),
    (
        "Freight Fate stations, your playlists and favorites, and stations nearby. Double tap one to tune it.",
        "Freight Fate stations, your playlists and favorites, and stations nearby. {{m:choose}} one to tune it.",
    ),
    (
        "Freight Fate stations, your favorites, and stations nearby. Double tap one to tune it.",
        "Freight Fate stations, your favorites, and stations nearby. {{m:choose}} one to tune it.",
    ),
    (
        "Local stations, plus the web, satellite, AFN and international stations that come in everywhere. Double tap one to tune it.",
        "Local stations, plus the web, satellite, AFN and international stations that come in everywhere. {{m:choose}} one to tune it.",
    ),
    ("Double tap tunes this station.", "{{m:choose}} tunes this station."),
    (
        "Shows the next results. A three-finger flick right does the same.",
        "Shows the next results.[[ {{ma:ten_forward}} does the same.]]",
    ),
    (
        "Shows the earlier results. A three-finger flick left does the same.",
        "Shows the earlier results.[[ {{ma:ten_back}} does the same.]]",
    ),
    (
        "Double tap lists this category. Stations in range list first.",
        "{{m:choose}} lists this category. Stations in range list first.",
    ),
    // How to play.
    (
        "Flick right or left to move to the next or previous option. Double tap chooses it. Tap reads it again.",
        "{{mpair:next_option:previous_option|Flick right or left to move to the next or previous option|to move to the next option|to move to the previous one}}. {{m:choose}} chooses it.[[ {{m:read_again}} reads it again.]]",
    ),
    (
        "Flick down with two fingers to go back. Flick up or down with three fingers to jump to the first or last option.",
        "{{m:back}} to go back.[[ {{mpair:first_option:last_option|Flick up or down with three fingers to jump to the first or last option|to jump to the first option|to jump to the last}}.]]",
    ),
    (
        "Flick left or right with three fingers to move ten options back or forward.",
        "{{mpair:ten_back:ten_forward|Flick left or right with three fingers to move ten options back or forward|to move ten options back|to move ten options forward}}.",
    ),
    (
        "On a setting, flick up for its next value and down for the previous one.",
        "On a setting, {{mpair:next_value:previous_value|flick up for its next value and down for the previous one|for its next value|for the previous one}}.",
    ),
    (
        "Flick up with two fingers to hear what the selected option does.",
        "{{m:help}} to hear what the selected option does.",
    ),
    (
        "Flick left with two fingers to repeat the latest message, then step back. Flick right with two fingers to move forward.",
        "[[{{m:previous_message}} to repeat the latest message, then step back.]][[ {{m:next_message}} to move forward.]]",
    ),
    (
        "Tap with two fingers to stop speech.",
        "{{m:stop_speech}} to stop speech.",
    ),
    (
        "In How to play, flick right or left to read one line at a time. Flick up for the next page and down for the previous one. Double tap reads the whole page.",
        "In How to play, {{mpair:next_option:previous_option|flick right or left to read one line at a time|for the next line|for the previous one}}.[[ {{mpair:next_value:previous_value|Flick up for the next page and down for the previous one|for the next page|for the previous one}}.]] {{m:choose}} reads the whole page.",
    ),
    (
        "Flick up with three fingers for the first page, and down for the last.",
        "{{mpair:first_option:last_option|Flick up with three fingers for the first page, and down for the last|for the first page|for the last}}.",
    ),
    (
        "Practice gestures names each gesture without moving the truck. It is on the main and pause menus. Flick down with two fingers twice to leave.",
        "Practice gestures names each gesture without moving the truck. It is on the main and pause menus. {{m:back}} twice to leave.",
    ),
    (
        "Flick right or left to choose an app, and double tap to open it. Flick down with two fingers to return.",
        "{{mpair:next_option:previous_option|Flick right or left to choose an app|for the next app|for the previous one}}, and {{m:choose}} to open it. {{m:back}} to return.",
    ),
    (
        "In a report, flick right or left to move through the information, and double tap to repeat what you selected. Flick down with two fingers to return to Driver apps, then to driving status.",
        "In a report, {{mpair:next_option:previous_option|flick right or left to move through the information|for the next line|for the previous one}}, and {{m:choose}} to repeat what you selected. {{m:back}} to return to Driver apps, then to driving status.",
    ),
    (
        "Settings save as you change them. Flick right or left to choose a setting, then flick up for its next value or down for the previous one.",
        "Settings save as you change them. {{mpair:next_option:previous_option|Flick right or left to choose a setting|for the next setting|for the previous one}}[[, then {{mpair:next_value:previous_value|flick up for its next value or down for the previous one|for its next value|for the previous one}}]].",
    ),
    (
        "Flick up with two fingers on a setting to hear what it does.",
        "{{m:help}} on a setting to hear what it does.",
    ),
    (
        "Drivers on duty refreshes about once a minute. Double tap a driver for their public profile. Driver directory includes drivers who are not currently playing; Check again refreshes it.",
        "Drivers on duty refreshes about once a minute. {{m:choose}} a driver for their public profile. Driver directory includes drivers who are not currently playing; Check again refreshes it.",
    ),
    (
        "Why can I not accept a load? It may need a certificate, endorsement, or trailer you do not have. Flick up with two fingers on the load for its requirements, and Licenses and training offers the courses.",
        "Why can I not accept a load? It may need a certificate, endorsement, or trailer you do not have.[[ {{m:help}} on the load for its requirements, and]] Licenses and training offers the courses.",
    ),
    (
        "Jobs name cargo, weight, pay, deadline, facilities, and equipment requirements. Flick up with two fingers on a job for the details. Fuel adds weight, so check the weight before filling up on a load near the limit.",
        "Jobs name cargo, weight, pay, deadline, facilities, and equipment requirements.[[ {{m:help}} on a job for the details.]] Fuel adds weight, so check the weight before filling up on a load near the limit.",
    ),
    (
        "Facilities determine local cargo. Dispatch routes include stops for fuel and legal rest. Flick up with two fingers on a load for its requirements before you accept it.",
        "Facilities determine local cargo. Dispatch routes include stops for fuel and legal rest.[[ {{m:help}} on a load for its requirements before you accept it.]]",
    ),
    (
        "Everything else is on the three-finger tap list. Tap with three fingers, flick to a command, and double tap to run it.",
        "Everything else is on the three-finger tap list. Tap with three fingers, flick to a command, and {{m:choose}} to run it.",
    ),
    // The same line once the driving list moved (How to play's template).
    (
        "Everything else is on {{list}}. {{do:command_list}}, flick to a command, and double tap to run it.",
        "Everything else is on {{list}}. {{do:command_list}}, flick to a command, and {{m:choose}} to run it.",
    ),
    (
        "Open driving status with a three-finger tap, then a double tap, and choose Driver apps.",
        "Open driving status with a three-finger tap, then {{ma:choose}}, and choose Driver apps.",
    ),
];

/// One placeholder of a template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token<'a> {
    Do(MenuCommand),
    Noun(MenuCommand),
    Pair {
        first: MenuCommand,
        second: MenuCommand,
        today: &'a str,
        tails: [&'a str; 2],
    },
}

impl<'a> Token<'a> {
    fn parse(token: &'a str) -> Option<Token<'a>> {
        let (kind, rest) = token.split_once(':')?;
        Some(match kind {
            "m" => Token::Do(MenuCommand::from_id(rest)?),
            "ma" => Token::Noun(MenuCommand::from_id(rest)?),
            "mpair" => {
                let mut parts = rest.split('|');
                let (first, second) = parts.next()?.split_once(':')?;
                Token::Pair {
                    first: MenuCommand::from_id(first)?,
                    second: MenuCommand::from_id(second)?,
                    today: parts.next()?,
                    tails: [parts.next()?, parts.next()?],
                }
            }
            _ => return None,
        })
    }

    fn commands(self) -> Vec<MenuCommand> {
        match self {
            Token::Do(command) | Token::Noun(command) => vec![command],
            Token::Pair { first, second, .. } => vec![first, second],
        }
    }

    /// The token's words for `b`'s layout; `opens` when it starts a
    /// sentence. `None` when nothing reaches what it names.
    fn words(self, b: &KeyBindings, opens: bool) -> Option<String> {
        let form = if opens {
            TouchForm::Opening
        } else {
            TouchForm::Mid
        };
        let text = match self {
            Token::Do(command) => b.menu_words(command, form)?,
            Token::Noun(command) => b.menu_words(command, TouchForm::Noun)?,
            Token::Pair {
                first,
                second,
                today,
                tails,
            } => {
                if b.menu_at_default(first) && b.menu_at_default(second) {
                    today.to_string()
                } else {
                    let parts: Vec<String> =
                        [(first, form, tails[0]), (second, TouchForm::Mid, tails[1])]
                            .into_iter()
                            .filter_map(|(command, form, tail)| {
                                let words = b.menu_words(command, form)?;
                                Some(if tail.is_empty() {
                                    words
                                } else {
                                    format!("{words} {tail}")
                                })
                            })
                            .collect();
                    let joiner = if tails.iter().all(|tail| tail.is_empty()) {
                        " or "
                    } else {
                        ", or "
                    };
                    match parts.as_slice() {
                        [] => return None,
                        _ => parts.join(joiner),
                    }
                }
            }
        };
        Some(if opens {
            sentence_start(&text)
        } else {
            lower_first(&text)
        })
    }
}

/// The template's tokens, in order; `None` for one it cannot read (which
/// may be How to play's own).
fn tokens(template: &str) -> Vec<Option<Token<'_>>> {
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

/// Whether the text before a placeholder ends a sentence.
fn opens(before: &str) -> bool {
    let before = before.trim_end();
    before.is_empty() || before.ends_with(['.', '?', '!'])
}

/// Fill `template`'s placeholders onto `out`; `None` when one names a
/// command nothing reaches. `[[...]]` parts are filled on their own and
/// left out when one inside them is `None`.
fn render_into(b: &KeyBindings, out: &mut String, template: &str) -> Option<()> {
    let mut rest = template;
    loop {
        let token = rest.find("{{");
        let part = rest.find("[[");
        let token_first = match (token, part) {
            (Some(token), Some(part)) => token < part,
            (Some(_), None) => true,
            _ => false,
        };
        match (token, part) {
            (Some(start), _) if token_first => {
                let len = rest[start..].find("}}")?;
                out.push_str(&rest[..start]);
                let raw = &rest[start + 2..start + len];
                match Token::parse(raw) {
                    Some(token) => {
                        let opens = opens(out);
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
            (_, Some(start)) => {
                let len = rest[start..].find("]]")?;
                out.push_str(&rest[..start]);
                let inner = &rest[start + 2..start + len];
                let mut part = out.clone();
                if render_into(b, &mut part, inner).is_some() {
                    *out = part;
                }
                rest = &rest[start + len + 2..];
            }
            _ => {
                out.push_str(rest);
                return Some(());
            }
        }
    }
}

/// A sentence a dropped part left starting with ", and": it starts on its
/// own instead.
fn tidy(text: String) -> String {
    let mut out = text;
    while let Some(at) = out.find("., and ") {
        let rest = sentence_start(&out[at + "., and ".len()..]);
        out = format!("{}. {rest}", &out[..at]);
    }
    out.trim().to_string()
}

impl KeyBindings {
    /// The gesture that runs menu command `command`, in `form`: its default
    /// row while that still runs it, else the first row that does. Go back
    /// with no row is the two-finger scrub. `None` when nothing runs it.
    pub fn menu_words(&self, command: MenuCommand, form: TouchForm) -> Option<String> {
        let text = match self.menu_row_for(command) {
            Some(row) => {
                let words = row.words();
                match form {
                    TouchForm::Noun => words.noun.to_string(),
                    _ => words.instruction.to_string(),
                }
            }
            None if command == MenuCommand::Back => match form {
                TouchForm::Noun => "a two-finger scrub".to_string(),
                _ => "Scrub with two fingers".to_string(),
            },
            None => return None,
        };
        Some(match form {
            TouchForm::Mid => lower_first(&text),
            _ => text,
        })
    }

    /// Whether `command` is named as the default layout names it.
    pub fn menu_at_default(&self, command: MenuCommand) -> bool {
        self.menu_words(command, TouchForm::Opening)
            == DEFAULTS.menu_words(command, TouchForm::Opening)
    }

    /// The words for `command` in `form` once the player moved it; `None`
    /// while it is where the default layout has it, so the caller keeps
    /// its own line. `Some("")` when no gesture runs it.
    pub fn menu_moved(&self, command: MenuCommand, form: TouchForm) -> Option<String> {
        if self.menu_at_default(command) {
            return None;
        }
        Some(self.menu_words(command, form).unwrap_or_default())
    }

    /// A menu line as the player's layout reads it: `line` itself while
    /// every menu gesture it names is where the default layout has it, its
    /// template filled in once one moved, and an empty line when the
    /// template's instruction has no gesture at all.
    pub fn menu_line<'a>(&self, line: &'a str) -> Cow<'a, str> {
        let Some((_, template)) = MENU_LINES.iter().find(|(today, _)| *today == line) else {
            return Cow::Borrowed(line);
        };
        let moved = tokens(template)
            .into_iter()
            .flatten()
            .flat_map(Token::commands)
            .any(|command| !self.menu_at_default(command));
        if !moved {
            return Cow::Borrowed(line);
        }
        Cow::Owned(self.render_menu(template).unwrap_or_default())
    }

    /// Fill a template's menu placeholders for this layout; `None` when one
    /// outside a `[[...]]` part names a command nothing reaches.
    pub fn render_menu(&self, template: &str) -> Option<String> {
        let mut out = String::with_capacity(template.len());
        render_into(self, &mut out, template)?;
        Some(tidy(out))
    }
}

#[cfg(test)]
mod tests;
