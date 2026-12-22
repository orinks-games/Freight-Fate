//! SDL drops Windows keys with zero scan codes except arrows; braille notetakers and automation tools can send keys that way.

#[cfg(windows)]
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
#[cfg(windows)]
use std::sync::OnceLock;

use crate::states::base::Key;
#[cfg(windows)]
use ff_core::session_end::{SessionAction, SessionEvent, WindowsSession};

#[cfg(windows)]
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
#[cfg(windows)]
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MapVirtualKeyW, VkKeyScanW, MAPVK_VK_TO_VSC_EX, VK_PACKET,
};
#[cfg(windows)]
use windows_sys::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RID_INPUT, RIM_TYPEKEYBOARD,
};
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, SetWindowLongPtrW, GWLP_WNDPROC, RI_KEY_BREAK, RI_KEY_E0,
    WM_CHAR, WM_ENDSESSION, WM_INPUT, WM_KEYDOWN, WM_KEYUP, WM_QUERYENDSESSION, WM_SYSKEYDOWN,
    WM_SYSKEYUP, WNDPROC,
};

/// A press or release observed directly from a physical hardware keyboard via
/// Windows Raw Input (`WM_INPUT` with a non-null device handle), bypassing
/// screen-reader keyboard hooks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PhysicalKeyEvent {
    Down(Key),
    Up(Key),
}

const RI_KEY_BREAK_FLAG: u16 = 0x0001;
const RI_KEY_E0_FLAG: u16 = 0x0002;

fn key_from_vk(vk: u16) -> Option<Key> {
    match vk {
        0x25 => Some(Key::Left),
        0x26 => Some(Key::Up),
        0x27 => Some(Key::Right),
        0x28 => Some(Key::Down),
        0x20 => Some(Key::Space),
        0x0D => Some(Key::Return),
        0x1B => Some(Key::Escape),
        0x09 => Some(Key::Tab),
        0x08 => Some(Key::Backspace),
        0x41 => Some(Key::A),
        0x42 => Some(Key::B),
        0x43 => Some(Key::C),
        0x44 => Some(Key::D),
        0x45 => Some(Key::E),
        0x46 => Some(Key::F),
        0x47 => Some(Key::G),
        0x48 => Some(Key::H),
        0x49 => Some(Key::I),
        0x4A => Some(Key::J),
        0x4B => Some(Key::K),
        0x4C => Some(Key::L),
        0x4D => Some(Key::M),
        0x4E => Some(Key::N),
        0x4F => Some(Key::O),
        0x50 => Some(Key::P),
        0x51 => Some(Key::Q),
        0x52 => Some(Key::R),
        0x53 => Some(Key::S),
        0x54 => Some(Key::T),
        0x55 => Some(Key::U),
        0x56 => Some(Key::V),
        0x57 => Some(Key::W),
        0x58 => Some(Key::X),
        0x59 => Some(Key::Y),
        0x5A => Some(Key::Z),
        _ => None,
    }
}

/// Tracks which hardware keys are currently down so Windows Raw Input
/// auto-repeat `Down` messages do not re-trigger `physical_press` after a
/// menu-to-driving state transition cleared held inputs.
#[derive(Default)]
struct RawKeyboardTracker {
    down: HashSet<Key>,
}

impl RawKeyboardTracker {
    fn process(&mut self, has_device: bool, vk: u16, flags: u16) -> Option<PhysicalKeyEvent> {
        let event = parse_raw_keyboard_event(has_device, vk, flags)?;
        match event {
            PhysicalKeyEvent::Down(key) => {
                if self.down.insert(key) {
                    Some(PhysicalKeyEvent::Down(key))
                } else {
                    None
                }
            }
            PhysicalKeyEvent::Up(key) => {
                self.down.remove(&key);
                Some(PhysicalKeyEvent::Up(key))
            }
        }
    }

    #[cfg(windows)]
    fn clear(&mut self) {
        self.down.clear();
    }
}

fn parse_raw_keyboard_event(has_device: bool, vk: u16, flags: u16) -> Option<PhysicalKeyEvent> {
    if !has_device {
        return None;
    }
    // With Num Lock off, keypad 2/4/6/8 report VK_LEFT..=VK_DOWN without the
    // E0 extended-key flag; only dedicated arrow keys carry RI_KEY_E0.
    if matches!(vk, 0x25..=0x28) && flags & RI_KEY_E0_FLAG == 0 {
        return None;
    }
    let key = key_from_vk(vk)?;
    if flags & RI_KEY_BREAK_FLAG != 0 {
        Some(PhysicalKeyEvent::Up(key))
    } else {
        Some(PhysicalKeyEvent::Down(key))
    }
}

const SCAN_CODE_MASK: u64 = 0xff << 16;
const EXTENDED_KEY_MASK: u64 = 1 << 24;

fn fill_scan_code(lparam: isize, mapped: u32) -> isize {
    let value = lparam as u64;
    if value & SCAN_CODE_MASK != 0 || mapped == 0 {
        return lparam;
    }

    let mut patched = value | (u64::from(mapped & 0xff) << 16);
    if is_extended_scan(mapped) {
        patched |= EXTENDED_KEY_MASK;
    }
    patched as isize
}

fn key_lparam(scan: u32, extended: bool, up: bool) -> isize {
    let mut value = 1 | (u64::from(scan & 0xff) << 16);
    if extended {
        value |= EXTENDED_KEY_MASK;
    }
    if up {
        value |= 0xc000_0000;
    }
    value as isize
}

fn is_extended_scan(mapped: u32) -> bool {
    matches!(mapped >> 8, 0xe0 | 0xe1)
}

#[cfg(windows)]
static PREVIOUS_WNDPROC: OnceLock<WNDPROC> = OnceLock::new();

#[cfg(windows)]
thread_local! {
    static SESSION: Cell<WindowsSession> = const { Cell::new(WindowsSession::Running) };
    static PACKET_CHAR_PENDING: Cell<bool> = const { Cell::new(false) };
    static PACKET_KEY_TO_RELEASE: Cell<Option<(u32, u32)>> = const { Cell::new(None) };
    static PHYSICAL_KEYS: RefCell<Vec<PhysicalKeyEvent>> = const { RefCell::new(Vec::new()) };
    static RAW_TRACKER: RefCell<RawKeyboardTracker> = RefCell::new(RawKeyboardTracker::default());
}

#[cfg(windows)]
pub(super) fn drain_physical_keys() -> Vec<PhysicalKeyEvent> {
    PHYSICAL_KEYS.with(|events| std::mem::take(&mut *events.borrow_mut()))
}

#[cfg(windows)]
pub(super) fn clear_physical_state() {
    RAW_TRACKER.with(|tracker| tracker.borrow_mut().clear());
    PHYSICAL_KEYS.with(|events| events.borrow_mut().clear());
}

#[cfg(windows)]
fn register_raw_keyboard(hwnd: HWND) {
    // Generic Desktop (0x01) / Keyboard (0x06), foreground-only (`dwFlags = 0`).
    let device = RAWINPUTDEVICE {
        usUsagePage: 0x01,
        usUsage: 0x06,
        dwFlags: 0,
        hwndTarget: hwnd,
    };
    // SAFETY: `device` is a valid `RAWINPUTDEVICE` for the duration of the call
    // and `hwnd` is the live SDL window handle.
    let ok = unsafe {
        RegisterRawInputDevices(&device, 1, std::mem::size_of::<RAWINPUTDEVICE>() as u32)
    };
    if ok == 0 {
        log::warn!("keyboard: could not register raw keyboard input");
    }
}

#[cfg(windows)]
fn record_raw_input(lparam: LPARAM) {
    let mut raw: RAWINPUT = unsafe { std::mem::zeroed() };
    let mut size = std::mem::size_of::<RAWINPUT>() as u32;
    // SAFETY: `raw` is a stack-allocated `RAWINPUT` buffer of `size` bytes and
    // `lparam` is the `HRAWINPUT` handle from `WM_INPUT`.
    let written = unsafe {
        GetRawInputData(
            lparam as HRAWINPUT,
            RID_INPUT,
            (&mut raw as *mut RAWINPUT).cast(),
            &mut size,
            std::mem::size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if written == u32::MAX || raw.header.dwType != RIM_TYPEKEYBOARD {
        return;
    }
    // SAFETY: `dwType == RIM_TYPEKEYBOARD` selects the `keyboard` union field.
    let kb = unsafe { raw.data.keyboard };
    let has_device = !raw.header.hDevice.is_null();
    let mut flags = 0u16;
    if kb.Flags & (RI_KEY_BREAK as u16) != 0 {
        flags |= RI_KEY_BREAK_FLAG;
    }
    if kb.Flags & (RI_KEY_E0 as u16) != 0 {
        flags |= RI_KEY_E0_FLAG;
    }
    let event =
        RAW_TRACKER.with(|tracker| tracker.borrow_mut().process(has_device, kb.VKey, flags));
    if let Some(event) = event {
        PHYSICAL_KEYS.with(|events| events.borrow_mut().push(event));
    }
}

#[cfg(windows)]
pub(super) fn install(hwnd: isize) {
    PREVIOUS_WNDPROC.get_or_init(|| {
        // SAFETY: hwnd came from the live SDL Win32 window; the replacement
        // procedure forwards every message to the procedure returned here.
        let previous = unsafe {
            SetWindowLongPtrW(
                hwnd as HWND,
                GWLP_WNDPROC,
                window_proc as *const () as usize as isize,
            )
        };
        if previous == 0 {
            log::warn!("keyboard: could not subclass the SDL window");
            return None;
        }
        register_raw_keyboard(hwnd as HWND);
        // SAFETY: SetWindowLongPtrW returned the previous non-null WNDPROC.
        unsafe { std::mem::transmute::<isize, WNDPROC>(previous) }
    });
}

#[cfg(windows)]
fn forward(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match PREVIOUS_WNDPROC.get().copied().flatten() {
        // SAFETY: the original SDL procedure is retained for this live window.
        Some(previous) => unsafe { CallWindowProcW(Some(previous), hwnd, message, wparam, lparam) },
        // SAFETY: this is only reached if subclass installation failed.
        None => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

#[cfg(windows)]
unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let session_event = match message {
        WM_QUERYENDSESSION => Some(SessionEvent::Query),
        WM_ENDSESSION => Some(SessionEvent::End(wparam != 0)),
        _ => None,
    };
    if let Some(event) = session_event {
        let action = SESSION.with(|session| {
            let (next, action) = session.get().next(event);
            session.set(next);
            action
        });
        match action {
            SessionAction::Allow => {
                log::info!("Windows asked to end the session; allowing it");
                return 1;
            }
            SessionAction::Cancel => log::info!("Windows cancelled ending the session"),
            SessionAction::End => {
                log::info!("Windows is ending the session; quitting");
                log::logger().flush();
                // Window messages can re-enter SDL while a state is borrowed.
                // Only the marker is safe here: no career, settings or services.
                crate::problem_reports::end_session_bounded();
            }
            SessionAction::None => {}
        }
        return 0;
    }
    let packet_key = wparam == usize::from(VK_PACKET);
    match message {
        WM_INPUT => {
            record_raw_input(lparam);
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if packet_key => {
            PACKET_CHAR_PENDING.with(|pending| pending.set(true));
            PACKET_KEY_TO_RELEASE.with(|key| key.set(None));
        }
        WM_KEYUP | WM_SYSKEYUP if packet_key => {
            PACKET_CHAR_PENDING.with(|pending| pending.set(false));
            if let Some((vk, mapped)) = PACKET_KEY_TO_RELEASE.with(Cell::take) {
                let key_up = key_lparam(mapped, is_extended_scan(mapped), true);
                let _ = forward(hwnd, WM_KEYUP, vk as WPARAM, key_up);
            }
            return forward(hwnd, message, wparam, lparam);
        }
        WM_CHAR => {
            if PACKET_CHAR_PENDING.with(|pending| pending.replace(false)) {
                synthesize_packet_key(hwnd, wparam as u16);
            }
        }
        WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP
            if lparam as u64 & SCAN_CODE_MASK == 0 =>
        {
            // SAFETY: MapVirtualKeyW accepts any virtual-key code and does
            // not retain or dereference the supplied value.
            let mapped = unsafe { MapVirtualKeyW(wparam as u32, MAPVK_VK_TO_VSC_EX) };
            return forward(hwnd, message, wparam, fill_scan_code(lparam, mapped));
        }
        _ => {}
    }
    forward(hwnd, message, wparam, lparam)
}

#[cfg(windows)]
fn synthesize_packet_key(hwnd: HWND, character: u16) {
    // SAFETY: VkKeyScanW maps a UTF-16 code unit using the current keyboard
    // layout and does not retain the character.
    let translated = unsafe { VkKeyScanW(character) } as u16;
    let vk = u32::from(translated & 0xff);
    if vk == 0xff {
        return;
    }

    // SAFETY: MapVirtualKeyW accepts the virtual-key value returned above.
    let mapped = unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_VSC_EX) };
    if mapped == 0 {
        return;
    }

    let key_down = key_lparam(mapped, is_extended_scan(mapped), false);
    let _ = forward(hwnd, WM_KEYDOWN, vk as WPARAM, key_down);
    PACKET_KEY_TO_RELEASE.with(|key| key.set(Some((vk, mapped))));
}

#[cfg(test)]
mod tests {
    use super::{fill_scan_code, key_lparam};

    #[test]
    fn fills_return_scan_code_without_extended_flag() {
        let patched = fill_scan_code(0, 0x1c) as u64;
        assert_eq!((patched >> 16) & 0xff, 0x1c);
        assert_eq!((patched >> 24) & 1, 0);
    }

    #[test]
    fn fills_up_arrow_scan_code_and_extended_flag() {
        let patched = fill_scan_code(0, 0xe048) as u64;
        assert_eq!((patched >> 16) & 0xff, 0x48);
        assert_eq!((patched >> 24) & 1, 1);
    }

    #[test]
    fn leaves_an_existing_scan_code_unchanged() {
        let lparam = 0x0039_0007;
        assert_eq!(fill_scan_code(lparam, 0xe048), lparam);
    }

    #[test]
    fn leaves_an_unmapped_key_unchanged() {
        let lparam = 0x1234_0007;
        assert_eq!(fill_scan_code(lparam, 0), lparam);
    }

    #[test]
    fn preserves_sender_extended_flag() {
        let lparam = 1 << 24;
        assert_eq!(
            fill_scan_code(lparam, 0x1c) as u64,
            (1 << 24) | (0x1c << 16)
        );
    }

    #[test]
    fn preserves_repeat_count_and_key_up_context_bits() {
        let lparam = 0xe000_0007u32 as isize;
        let patched = fill_scan_code(lparam, 0x1c) as u64;
        assert_eq!(patched & 0xffff, 7);
        assert_eq!(patched & 0xe000_0000, 0xe000_0000);
    }

    #[test]
    fn builds_key_down_and_key_up_lparams() {
        assert_eq!(key_lparam(0x1c, false, false), 0x001c_0001);
        assert_eq!(key_lparam(0xe048, true, true) as u64, 0xc148_0001);
    }

    #[test]
    fn raw_keyboard_event_requires_hardware_device_and_maps_arrows() {
        use super::{
            parse_raw_keyboard_event, PhysicalKeyEvent, RI_KEY_BREAK_FLAG, RI_KEY_E0_FLAG,
        };
        use crate::states::base::Key;

        // Synthetic SendInput (null device handle) is ignored.
        assert_eq!(parse_raw_keyboard_event(false, 0x26, RI_KEY_E0_FLAG), None);
        assert_eq!(
            parse_raw_keyboard_event(false, 0x26, RI_KEY_E0_FLAG | RI_KEY_BREAK_FLAG),
            None
        );

        // Keypad 8/2 with Num Lock off report VK_UP/VK_DOWN without RI_KEY_E0
        // and must not be treated as dedicated arrow keys.
        assert_eq!(parse_raw_keyboard_event(true, 0x26, 0), None);
        assert_eq!(
            parse_raw_keyboard_event(true, 0x28, RI_KEY_BREAK_FLAG),
            None
        );

        // Hardware dedicated Up/Down Arrow press and release carry RI_KEY_E0.
        assert_eq!(
            parse_raw_keyboard_event(true, 0x26, RI_KEY_E0_FLAG),
            Some(PhysicalKeyEvent::Down(Key::Up))
        );
        assert_eq!(
            parse_raw_keyboard_event(true, 0x26, RI_KEY_E0_FLAG | RI_KEY_BREAK_FLAG),
            Some(PhysicalKeyEvent::Up(Key::Up))
        );
        assert_eq!(
            parse_raw_keyboard_event(true, 0x28, RI_KEY_E0_FLAG | RI_KEY_BREAK_FLAG),
            Some(PhysicalKeyEvent::Up(Key::Down))
        );
    }

    #[test]
    fn raw_keyboard_tracker_suppresses_auto_repeat_downs_until_release() {
        use super::{PhysicalKeyEvent, RawKeyboardTracker, RI_KEY_BREAK_FLAG, RI_KEY_E0_FLAG};
        use crate::states::base::Key;

        let mut tracker = RawKeyboardTracker::default();
        // Initial physical Up Arrow press emits Down.
        assert_eq!(
            tracker.process(true, 0x26, RI_KEY_E0_FLAG),
            Some(PhysicalKeyEvent::Down(Key::Up))
        );
        // Subsequent Windows Raw Input auto-repeat Down messages while still
        // held are suppressed so unpausing cannot reactivate acceleration.
        assert_eq!(tracker.process(true, 0x26, RI_KEY_E0_FLAG), None);
        assert_eq!(tracker.process(true, 0x26, RI_KEY_E0_FLAG), None);

        // Physical release emits Up and allows the next fresh press through.
        assert_eq!(
            tracker.process(true, 0x26, RI_KEY_E0_FLAG | RI_KEY_BREAK_FLAG),
            Some(PhysicalKeyEvent::Up(Key::Up))
        );
        assert_eq!(
            tracker.process(true, 0x26, RI_KEY_E0_FLAG),
            Some(PhysicalKeyEvent::Down(Key::Up))
        );
    }
}
