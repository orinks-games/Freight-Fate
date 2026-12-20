fn allows_direct_touch(active: bool, held: bool, keyboard: bool, field: bool) -> bool {
    active && !held && !keyboard && !field
}

/// On iOS 17+, `UIAccessibilityDirectTouchOptionRequiresActivation` uses
/// VoiceOver's double tap to start Direct Touch; consuming `accessibilityActivate`
/// there interferes with entering Direct Touch and emits a spurious activate.
fn consumes_accessibility_activate(
    requires_activation: bool,
    allows_direct_touch: bool,
    voice_over_running: bool,
) -> bool {
    !(requires_activation && allows_direct_touch && voice_over_running)
}

#[cfg(target_os = "ios")]
#[no_mangle]
extern "C" fn ff_touch_allows_direct_touch(
    active: i32,
    held: i32,
    keyboard: i32,
    field: i32,
) -> i32 {
    i32::from(allows_direct_touch(
        active != 0,
        held != 0,
        keyboard != 0,
        field != 0,
    ))
}

#[cfg(target_os = "ios")]
#[no_mangle]
extern "C" fn ff_touch_consumes_activate(
    requires_activation: i32,
    allows_direct_touch: i32,
    voice_over_running: i32,
) -> i32 {
    i32::from(consumes_accessibility_activate(
        requires_activation != 0,
        allows_direct_touch != 0,
        voice_over_running != 0,
    ))
}

#[cfg(test)]
mod tests {
    use super::{allows_direct_touch, consumes_accessibility_activate};
    use crate::app::lifecycle::sound_hold::{SoundEvent, SoundHold};

    #[test]
    fn a_call_blocks_direct_touch_even_when_the_game_stays_active() {
        let mut hold = SoundHold::Free;
        assert!(allows_direct_touch(true, hold.held(), false, false));
        for event in [
            SoundEvent::CallBegan,
            SoundEvent::SessionBegan,
            SoundEvent::SessionEnded,
            SoundEvent::BecameActive,
        ] {
            (hold, _) = hold.next(event);
            assert!(!allows_direct_touch(true, hold.held(), false, false));
        }
        (hold, _) = hold.next(SoundEvent::CallEnded);
        assert!(allows_direct_touch(true, hold.held(), false, false));
    }

    #[test]
    fn direct_touch_requires_the_foreground_and_no_keyboard_or_interruption() {
        let (hold, _) = SoundHold::Free.next(SoundEvent::SessionBegan);
        assert!(!allows_direct_touch(true, hold.held(), false, false));
        let (hold, _) = hold.next(SoundEvent::SessionEnded);
        assert!(!allows_direct_touch(false, hold.held(), false, false));
        assert!(!allows_direct_touch(true, hold.held(), true, false));
        assert!(!allows_direct_touch(true, hold.held(), false, true));
        assert!(allows_direct_touch(true, hold.held(), false, false));
    }

    #[test]
    fn voiceover_activation_is_left_to_direct_touch_when_required() {
        assert!(!consumes_accessibility_activate(true, true, true));
        assert!(consumes_accessibility_activate(false, true, true));
        assert!(consumes_accessibility_activate(true, false, true));
        assert!(consumes_accessibility_activate(true, true, false));
    }
}
