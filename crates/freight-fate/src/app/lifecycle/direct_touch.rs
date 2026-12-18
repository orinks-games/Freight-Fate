fn allows_direct_touch(active: bool, held: bool, keyboard: bool, field: bool) -> bool {
    active && !held && !keyboard && !field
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

#[cfg(test)]
mod tests {
    use super::allows_direct_touch;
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
}
