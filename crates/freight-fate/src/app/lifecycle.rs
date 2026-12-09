//! A phone app leaving and coming back: the actions of
//! [`ff_core::app_lifecycle`], applied to the game.
//!
//! The place lives on [`GameContext`], moved only by [`App::handle_app_event`]. The
//! platform's notifications reach it as [`InputEvent::App`]: SDL's four app
//! events on both phones (translated in `sdl_shell`), and on iOS the sound
//! session's interruptions and lost outputs from `ios/ff_lifecycle.m`. The
//! agent server sends the same events by name, so a drive can leave and come
//! back headless.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use ff_core::app_lifecycle::{AppAction, AppEvent, AppLifecycle, AppPlace, BackgroundDrive};
use serde_json::Value;

use super::{App, GameContext};
use crate::states::driving::DrivingState;

#[cfg(any(target_os = "ios", test))]
mod direct_touch;
#[cfg(any(target_os = "ios", test))]
mod sound_hold;

/// When the app started without being on screen, set once at boot.
static LAUNCHED_OUT_OF_SIGHT: OnceLock<Instant> = OnceLock::new();

/// How often the sound device's opener looks again for the app on screen.
const ON_SCREEN_POLL: Duration = Duration::from_millis(50);

/// An app seen this soon after an out-of-view start is a plain launch still
/// reading its first screen; seen later, iOS started it ahead of the player
/// (prewarming) and the first screen was read to nobody.
const FIRST_SCREEN_FRESH: Duration = Duration::from_secs(2);

/// At boot, after [`native::install`]: an app started out of view (iOS
/// prewarming) is not tracked for problem reports until it comes forward,
/// because iOS can suspend and end it there without a notification. An
/// earlier crash not yet offered keeps its marker, so a launch iOS discards
/// unseen still leaves the offer for the next one.
pub(crate) fn note_launch_place() {
    if native::seen_on_screen() {
        return;
    }
    let _ = LAUNCHED_OUT_OF_SIGHT.set(Instant::now());
    if crate::problem_reports::crash_offer_pending() {
        log::info!("app lifecycle: started out of view; the earlier crash stays marked");
        return;
    }
    log::info!("app lifecycle: started out of view; the run is tracked once it is on screen");
    crate::problem_reports::end_session();
}

/// Where a new game's lifecycle starts, as [`note_launch_place`] found it.
pub(crate) fn at_launch() -> AppLifecycle {
    if LAUNCHED_OUT_OF_SIGHT.get().is_some() {
        AppLifecycle::launching()
    } else {
        AppLifecycle::default()
    }
}

/// Whether `action`, on leaving [`AppPlace::Launching`] `since_launch`
/// after boot, still runs: the first screen is read again only when it was
/// read out of view long before.
fn runs_on_first_sight(action: AppAction, since_launch: Duration) -> bool {
    action != AppAction::ReadScreenAgain || since_launch >= FIRST_SCREEN_FRESH
}

/// `open`, run once the app has been on screen. iOS refuses to start sound
/// for an app out of view (OSStatus 561015905), so the sound device's
/// opener, on its own thread, waits for the app to come forward first.
pub(crate) fn open_on_screen<T>(
    open: impl FnOnce() -> T + Send + 'static,
) -> impl FnOnce() -> T + Send + 'static {
    open_when(native::seen_on_screen, ON_SCREEN_POLL, open)
}

/// `open`, run once `ready` says so, looking every `poll`.
fn open_when<T>(
    ready: impl Fn() -> bool + Send + 'static,
    poll: Duration,
    open: impl FnOnce() -> T + Send + 'static,
) -> impl FnOnce() -> T + Send + 'static {
    move || {
        if !ready() {
            log::info!("audio: the sound device opens once the app is on screen");
            while !ready() {
                std::thread::sleep(poll);
            }
        }
        open()
    }
}

/// Ask for the sound session again, then have the game's sound and the
/// built-in voice reopen their output if it is still silent at the next
/// check. iOS restarts an output a call stopped only when it says the app
/// should resume; without the wake the output waited out its stall check,
/// up to 16 s after a long call.
fn wake_sound() {
    if native::sound_held() {
        return;
    }
    native::wake_audio();
    crate::audio::wake_output();
    crate::speech::wake_builtin_voice_output();
    native::resume_output();
}

/// The save put down as the app reached the background, and the one it
/// stood in for, to be put back when the app returns.
#[derive(Debug)]
pub(crate) struct BackgroundSave {
    /// The drive's place as it went to the background.
    written: Option<Value>,
    /// The drive's last stop, which the career saves at.
    stop: Option<Value>,
    checkpointed_at: Instant,
}

enum BackgroundSaveKind {
    Transition,
    Checkpoint,
}

impl GameContext {
    pub(crate) fn sound_held(&self) -> bool {
        self.app_lifecycle.sound_taken || native::sound_held()
    }
}

impl App {
    /// Where the app is, for the agent server's `status`.
    pub fn app_place(&self) -> AppPlace {
        self.ctx.app_lifecycle.place
    }

    /// The place and whether the system holds the sound, for `status`.
    pub fn app_lifecycle(&self) -> AppLifecycle {
        self.ctx.app_lifecycle
    }

    /// One platform notification, through the place's transition.
    pub(crate) fn handle_app_event(&mut self, event: AppEvent) {
        let background_drive = if crate::device::iphone() {
            BackgroundDrive::ContinueWithAudio
        } else {
            BackgroundDrive::Pause
        };
        let (mut next, actions) = self
            .ctx
            .app_lifecycle
            .next_with_background_drive(event, background_drive);
        let sound_held = native::sound_held();
        if sound_held {
            next.sound_taken = true;
        }
        log::info!(
            "app lifecycle: {} while {} -> {}",
            event.key(),
            self.ctx.app_lifecycle.key(),
            next.key()
        );
        let first_sight = self.ctx.app_lifecycle.place == AppPlace::Launching;
        self.ctx.app_lifecycle = next;
        if event == AppEvent::AudioInterruptionBegan {
            self.ctx.speech.stop();
        }
        let since_launch = LAUNCHED_OUT_OF_SIGHT
            .get()
            .map_or(Duration::MAX, Instant::elapsed);
        for &action in actions {
            if (sound_held && action == AppAction::ReadScreenAgain)
                || (first_sight && !runs_on_first_sight(action, since_launch))
            {
                continue;
            }
            self.apply_app_action(action);
        }
    }

    fn apply_app_action(&mut self, action: AppAction) {
        match action {
            AppAction::ReleaseControls => {
                self.ctx.release_toggle_pedal();
                self.ctx.input.clear();
                if crate::device::iphone() {
                    self.ctx.controller.reset_analog();
                    // A held horn's key or button may never send its lift.
                    if let Some(state) = self.ctx.state() {
                        state.borrow_mut().touch_controls_released(
                            &mut self.ctx,
                            &[ff_core::touch_holds::HeldControl::Horn],
                        );
                    }
                }
                self.release_touch_holds(ff_core::touch_holds::HoldEvent::TakenAway);
            }
            AppAction::PauseDrive => {
                if let Some(state) = self.ctx.state() {
                    state.borrow_mut().on_app_leaving(&mut self.ctx);
                    self.ctx.run_deferred();
                }
            }
            AppAction::SaveForBackground => {
                // Post "Paused" before the OS can suspend us, but not while
                // the truck is still hauling with background audio.
                if !crate::device::iphone() || !self.driving_in_background() {
                    self.ctx.services.online.app_backgrounded();
                }
                self.save_for_background(BackgroundSaveKind::Transition);
            }
            AppAction::RestoreStopSave => self.restore_stop_save(),
            AppAction::EndReportSession => crate::problem_reports::end_session(),
            AppAction::ResumeReportSession => {
                crate::problem_reports::resume_session(&ff_core::settings::data_dir());
            }
            AppAction::WakeAudio => wake_sound(),
            AppAction::ReadScreenAgain => {
                if let Some(state) = self.ctx.state() {
                    state.borrow_mut().on_app_return(&mut self.ctx);
                    self.ctx.run_deferred();
                }
            }
        }
    }

    fn driving_in_background(&self) -> bool {
        self.app_place() == AppPlace::Background
            && self
                .ctx
                .state()
                .is_some_and(|state| state.borrow().as_any().is::<DrivingState>())
    }

    pub(super) fn checkpoint_background_drive(&mut self) {
        const CHECKPOINT_INTERVAL: Duration = Duration::from_secs(30);

        // A force-quit while suspended need not deliver WillTerminate.
        if self
            .background_save
            .as_ref()
            .is_some_and(|save| save.checkpointed_at.elapsed() >= CHECKPOINT_INTERVAL)
            && self.driving_in_background()
            && self
                .ctx
                .profile
                .as_ref()
                .is_some_and(|profile| profile.active_trip.is_some())
        {
            self.save_for_background(BackgroundSaveKind::Checkpoint);
        }
    }

    /// Write the career, and the drive in progress as it stands, so the
    /// game can recover it if the system ends the app in the background.
    ///
    /// The drive is saved in the shape a stop saves it in (the same
    /// snapshot an out-of-service order writes on the shoulder), so Continue
    /// after the app was ended resumes it here, parked. The write is one
    /// profile file, logged on both sides with its time.
    fn save_for_background(&mut self, kind: BackgroundSaveKind) {
        let started = Instant::now();
        log::info!("app lifecycle: background save started");
        if let Some(profile) = self.ctx.profile.as_ref() {
            // Only a drive the save already carries (from its dispatch or a
            // stop), the rule a settled roadside stop follows too.
            let carried = profile.active_trip.is_some();
            let drive = self
                .ctx
                .states()
                .into_iter()
                .rev()
                .filter(|_| carried)
                .find_map(|state| {
                    let state = state.try_borrow().ok()?;
                    let drive = state.as_any().downcast_ref::<DrivingState>()?;
                    Some(parked(drive.snapshot(&self.ctx)))
                });
            if let (Some(snapshot), Some(profile)) = (drive, self.ctx.profile.as_mut()) {
                let stop = profile.active_trip.replace(snapshot.clone());
                // A second background before the return keeps the first
                // stop: the snapshot just written is not a stop.
                let stop = match self.background_save.take() {
                    Some(earlier) if earlier.written == stop => earlier.stop,
                    _ => stop,
                };
                self.background_save = Some(BackgroundSave {
                    written: Some(snapshot),
                    stop,
                    checkpointed_at: started,
                });
            }
            match kind {
                BackgroundSaveKind::Transition => self.ctx.save_profile(),
                BackgroundSaveKind::Checkpoint => self.ctx.save_profile_locally(),
            }
        }
        log::info!(
            "app lifecycle: background save finished in {} ms",
            started.elapsed().as_millis()
        );
        native::background_saved();
    }

    /// Back from the background: the save points at the drive's last stop
    /// again, as a save does everywhere else in the game, unless the drive
    /// has written a newer stop since.
    fn restore_stop_save(&mut self) {
        let Some(saved) = self.background_save.take() else {
            return;
        };
        let Some(profile) = self.ctx.profile.as_mut() else {
            return;
        };
        if profile.active_trip != saved.written {
            return;
        }
        profile.active_trip = saved.stop;
        self.ctx.save_profile();
        log::info!("app lifecycle: the save is back at the last stop");
    }
}

/// A drive saved mid-road resumes stopped, so it is saved with the parking
/// brake set: the resume line then tells the truth about the brake, and the
/// truck holds where it was until the player drives off.
fn parked(mut snapshot: Value) -> Value {
    if let Some(air) = snapshot.get_mut("air_brake").and_then(Value::as_object_mut) {
        air.insert("parking_brake".to_string(), Value::Bool(true));
    }
    snapshot
}

/// The iOS sound session and background time (`ios/ff_lifecycle.m`).
#[cfg(target_os = "ios")]
pub(crate) mod native {
    use std::sync::Mutex;

    use ff_core::app_lifecycle::AppEvent;

    use super::sound_hold::{SoundEvent, SoundHold};

    static SOUND_HOLD: Mutex<SoundHold> = Mutex::new(SoundHold::Free);

    extern "C" {
        fn ff_lifecycle_install(
            terminating: extern "C" fn(),
            sound_event: extern "C" fn(i32) -> i32,
            sound_held: extern "C" fn() -> i32,
        );
        fn ff_lifecycle_next() -> i32;
        fn ff_lifecycle_background_saved();
        fn ff_lifecycle_wake_audio() -> i32;
        fn ff_lifecycle_seen() -> i32;
    }

    extern "C" fn terminating() {
        // The app is ended from the foreground (rare on iOS); nothing runs
        // after this returns, so the run is marked as ended here.
        crate::problem_reports::end_session();
    }

    extern "C" fn sound_event(code: i32) -> i32 {
        let event = match code {
            0 => SoundEvent::SessionBegan,
            1 => SoundEvent::SessionEnded,
            2 => SoundEvent::CallBegan,
            3 => SoundEvent::CallEnded,
            4 => SoundEvent::BecameActive,
            _ => return -1,
        };
        let mut hold = SOUND_HOLD.lock().expect("iOS sound hold");
        let (next, notification) = hold.next(event);
        *hold = next;
        if next.held() {
            crate::audio::set_output_suspended(true);
            crate::speech::set_voice_output_suspended(true);
        }
        notification
            .and_then(|event| {
                AppEvent::ALL
                    .iter()
                    .position(|&candidate| candidate == event)
            })
            .map_or(-1, |code| code as i32)
    }

    pub(super) fn sound_held() -> bool {
        SOUND_HOLD.lock().expect("iOS sound hold").held()
    }

    extern "C" fn sound_held_for_native() -> i32 {
        i32::from(sound_held())
    }

    pub(super) fn resume_output() {
        crate::audio::set_output_suspended(false);
        crate::speech::set_voice_output_suspended(false);
    }

    /// Set the sound session to play through the silent switch, mixed with
    /// other apps' sound, and watch for interruptions and
    /// lost outputs. Before the audio engine opens.
    pub(crate) fn install() {
        // SAFETY: called once on the main thread before the game loop; UIKit
        // keeps the function pointer for the life of the app.
        unsafe { ff_lifecycle_install(terminating, sound_event, sound_held_for_native) };
    }

    /// The next queued sound-session event.
    pub(crate) fn next_event() -> Option<ff_core::app_lifecycle::AppEvent> {
        loop {
            // SAFETY: a plain queue pop, no arguments.
            let code = unsafe { ff_lifecycle_next() };
            if code < 0 {
                return None;
            }
            if let Some(event) = ff_core::app_lifecycle::AppEvent::from_code(code) {
                return Some(event);
            }
        }
    }

    /// The background save is written; the extra time asked for it can end.
    pub(super) fn background_saved() {
        // SAFETY: ends the background task the bridge began, if any.
        unsafe { ff_lifecycle_background_saved() };
    }

    /// Whether the app has been active on screen in this run. Safe from any
    /// thread.
    pub(super) fn seen_on_screen() -> bool {
        // SAFETY: an atomic read, no arguments.
        unsafe { ff_lifecycle_seen() != 0 }
    }

    /// Ask for the sound session again after it was taken.
    pub(super) fn wake_audio() {
        // SAFETY: no arguments; the bridge logs its own failure.
        if unsafe { ff_lifecycle_wake_audio() } == 0 {
            log::warn!("app lifecycle: the sound session would not come back yet");
        }
    }
}

/// Everywhere else the system has no sound session to ask for, and no
/// background time to end.
#[cfg(not(target_os = "ios"))]
mod native {
    pub(super) fn seen_on_screen() -> bool {
        true
    }
    pub(super) fn background_saved() {}
    pub(super) fn wake_audio() {}
    pub(super) fn sound_held() -> bool {
        false
    }
    pub(super) fn resume_output() {}
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    use ff_core::app_lifecycle::{AppAction, AppEvent, AppPlace};
    use ff_core::data::world::get_world;
    use ff_core::models::jobs::{Job, CARGO_CATALOG};
    use ff_core::models::profile::{set_save_listener, Profile};
    use serde_json::json;

    use super::{open_when, runs_on_first_sight};
    use crate::app::testing::TestApp;
    use crate::states::driving::DrivingState;
    use crate::states::driving_core::DRIVE_PHASE_DELIVERY;

    #[test]
    fn the_opener_waits_until_the_app_is_on_screen() {
        let on_screen = Arc::new(AtomicBool::new(false));
        let opened = Arc::new(AtomicBool::new(false));
        let open = {
            let (on_screen, opened) = (on_screen.clone(), opened.clone());
            open_when(
                move || on_screen.load(Ordering::SeqCst),
                Duration::from_millis(1),
                move || opened.store(true, Ordering::SeqCst),
            )
        };
        let opener = std::thread::spawn(open);
        std::thread::sleep(Duration::from_millis(30));
        assert!(!opened.load(Ordering::SeqCst), "opened out of view");
        on_screen.store(true, Ordering::SeqCst);
        opener.join().unwrap();
        assert!(opened.load(Ordering::SeqCst));
    }

    /// A plain launch seen at once is still reading its first screen; one
    /// iOS prewarmed and the player opened later hears it read again.
    #[test]
    fn the_first_screen_is_read_again_only_after_a_prewarmed_start() {
        let soon = Duration::from_millis(300);
        let later = Duration::from_secs(90);
        assert!(!runs_on_first_sight(AppAction::ReadScreenAgain, soon));
        assert!(runs_on_first_sight(AppAction::ReadScreenAgain, later));
        assert!(runs_on_first_sight(AppAction::ResumeReportSession, soon));
        assert!(runs_on_first_sight(AppAction::WakeAudio, soon));
    }

    #[test]
    fn an_app_already_on_screen_opens_at_once() {
        let open = open_when(|| true, Duration::from_secs(60), || 7);
        assert_eq!(open(), 7);
    }

    #[test]
    fn periodic_background_checkpoints_save_locally_without_queuing_backups() {
        struct IPhoneRun;
        impl Drop for IPhoneRun {
            fn drop(&mut self) {
                crate::device::force_phone(false);
            }
        }

        let mut app = TestApp::new();
        let _phone = IPhoneRun;
        crate::device::force_phone(true);
        let route = get_world()
            .supported_route("Buffalo", "Rochester", None)
            .unwrap()
            .unwrap();
        let job = Job::new(
            &CARGO_CATALOG["general"],
            12.0,
            "Buffalo",
            "company yard",
            "Rochester",
            route.miles(),
            1000.0,
            12.0,
        );
        app.ctx.profile = Some(Profile::named_in("Phone", "Buffalo"));
        let mut drive =
            DrivingState::new(&mut app.ctx, job, route, None, DRIVE_PHASE_DELIVERY, None);
        app.ctx.profile.as_mut().unwrap().active_trip = Some(drive.snapshot(&app.ctx));
        drive.trip.position_mi = 10.0;
        let drive = crate::app::share(drive);
        app.ctx.push_shared_with(drive.clone(), false);
        app.ctx.run_deferred();
        let saves = Arc::new(AtomicUsize::new(0));
        let listener_saves = saves.clone();
        set_save_listener(Some(Arc::new(move |_| {
            listener_saves.fetch_add(1, Ordering::Relaxed);
        })));

        app.handle_app_event(AppEvent::DidEnterBackground);
        assert_eq!(app.app_place(), AppPlace::Background);
        assert_eq!(saves.load(Ordering::Relaxed), 1);
        let path = app.ctx.profile.as_ref().unwrap().path();
        for mile in [11.0, 12.0] {
            drive
                .borrow_mut()
                .as_any_mut()
                .downcast_mut::<DrivingState>()
                .unwrap()
                .trip
                .position_mi = mile;
            app.background_save.as_mut().unwrap().checkpointed_at -= Duration::from_secs(30);
            app.checkpoint_background_drive();
            let saved = Profile::load(&path).unwrap().active_trip.unwrap();
            assert_eq!(saved["position_mi"], json!(mile));
            assert_eq!(saves.load(Ordering::Relaxed), 1);
        }
    }
}
