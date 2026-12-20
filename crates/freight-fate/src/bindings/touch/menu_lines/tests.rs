//! Menu lines: today's words while the menu layout is the default, the
//! moved gestures once it is not.

use super::*;
use crate::bindings::MenuCommand as M;
use crate::touch::Gesture;

#[test]
fn every_template_reads_its_placeholders() {
    for (today, template) in MENU_LINES {
        for token in tokens(template) {
            if let Some(token) = token {
                assert!(!token.commands().is_empty());
            } else {
                // Only How to play's own placeholders are left unread.
                assert!(
                    today.contains("{{"),
                    "unreadable placeholder in: {template}"
                );
            }
        }
        assert_eq!(
            template.matches("[[").count(),
            template.matches("]]").count()
        );
    }
}

/// A placeholder outside a `[[...]]` part names a command that always has
/// a gesture, or the line names nothing else.
#[test]
fn commands_that_may_lose_their_gesture_sit_in_a_part() {
    let always = [M::NextOption, M::PreviousOption, M::Choose, M::Back];
    for (_, template) in MENU_LINES {
        let mut outside = String::new();
        let mut rest = *template;
        while let Some(start) = rest.find("[[") {
            outside.push_str(&rest[..start]);
            let end = rest[start..].find("]]").unwrap();
            rest = &rest[start + end + 2..];
        }
        outside.push_str(rest);
        let commands: Vec<M> = tokens(&outside)
            .into_iter()
            .flatten()
            .flat_map(Token::commands)
            .collect();
        if commands.iter().any(|c| !always.contains(c)) {
            // A line about one such command alone may drop out whole.
            assert!(commands.iter().all(|c| !always.contains(c)), "{template}");
        }
    }
}

#[test]
fn the_default_layout_reads_every_line_as_it_was() {
    let b = KeyBindings::default();
    for (today, _) in MENU_LINES {
        assert_eq!(b.menu_line(today), *today);
    }
    assert_eq!(b.menu_line("Not a menu line."), "Not a menu line.");
}

/// Filled in for the default layout, a template reads as today's line, so
/// a moved gesture changes only its own words. The lines listed name a
/// gesture with words the table does not have.
#[test]
fn templates_read_as_today_at_the_default() {
    let b = KeyBindings::default();
    let reworded = ["Flick right or left to read one line at a time."];
    for (today, template) in MENU_LINES {
        if reworded.iter().any(|start| today.starts_with(start)) {
            continue;
        }
        assert_eq!(
            b.render_menu(template).as_deref(),
            Some(*today),
            "{template}"
        );
    }
}

fn moved(changes: &[(Gesture, M)]) -> KeyBindings {
    let mut b = KeyBindings::default();
    for (gesture, command) in changes {
        b.set_menu_command(*gesture, *command);
    }
    b
}

#[test]
fn a_moved_layout_names_the_moved_gestures() {
    // Next option on flick up alone (Next value has no gesture now),
    // Previous option on flick down alone, Choose on tap alone.
    let b = moved(&[
        (Gesture::SwipeUp, M::NextOption),
        (Gesture::SwipeDown, M::PreviousOption),
        (Gesture::SwipeRight, M::Nothing),
        (Gesture::SwipeLeft, M::Nothing),
        (Gesture::Tap, M::Choose),
        (Gesture::DoubleTap, M::Nothing),
    ]);
    assert_eq!(
        b.menu_line(
            "Flick right or left to move and double tap to choose. Flick down with two \
             fingers to go back."
        ),
        "Flick up to move to the next option, or flick down to move to the previous one, \
         and tap to choose. Flick down with two fingers to go back."
    );
    assert_eq!(
        b.menu_line("Double tap tunes this station."),
        "Tap tunes this station."
    );
    // Neither value command has a gesture: the line has nothing to say.
    assert_eq!(b.menu_line("Flick up or down to change it."), "");

    let b = moved(&[
        (Gesture::SwipeRight, M::NextValue),
        (Gesture::SwipeLeft, M::PreviousValue),
        (Gesture::ThreeFingerHoldBegan, M::NextOption),
        (Gesture::RotateRight, M::PreviousOption),
    ]);
    assert_eq!(
        b.menu_line("Flick up or down to change it."),
        "Flick right for the next value, or flick left for the previous one."
    );
}

#[test]
fn only_choose_moved_keeps_the_rest_of_the_line() {
    let b = moved(&[(Gesture::Tap, M::Choose), (Gesture::DoubleTap, M::Nothing)]);
    assert_eq!(
        b.menu_line(
            "Flick right or left to move and double tap to choose. Flick down with two \
             fingers to go back."
        ),
        "Flick right or left to move and tap to choose. Flick down with two fingers to go \
         back."
    );
}

#[test]
fn a_command_with_no_gesture_drops_its_instruction() {
    let b = moved(&[(Gesture::TwoFingerSwipeUp, M::Nothing)]);
    assert_eq!(
        b.menu_line(
            "Double tap accepts. Flick up with two fingers for job details, and tap with \
             three fingers for the market."
        ),
        "Double tap accepts. Tap with three fingers for the market."
    );
    assert_eq!(
        b.menu_line(
            "Why can I not accept a load? It may need a certificate, endorsement, or trailer \
             you do not have. Flick up with two fingers on the load for its requirements, and \
             Licenses and training offers the courses."
        ),
        "Why can I not accept a load? It may need a certificate, endorsement, or trailer you \
         do not have. Licenses and training offers the courses."
    );
    assert_eq!(
        b.menu_line("Flick up with two fingers to hear what the selected option does."),
        ""
    );
}

#[test]
fn go_back_with_no_row_names_the_scrub() {
    let b = moved(&[(Gesture::TwoFingerSwipeDown, M::Nothing)]);
    assert_eq!(
        b.menu_line(
            "Flick right or left to move and double tap to choose. Flick down with two \
             fingers to go back."
        ),
        "Flick right or left to move and double tap to choose. Scrub with two fingers to go \
         back."
    );
}
