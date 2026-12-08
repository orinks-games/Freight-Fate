//! Where a phone app is (active, inactive, in the background), and what the
//! game does as it moves.
//!
//! iOS and Android tell an app about leaving in several notifications, in
//! orders that depend on how the player left: a call, Siri or the lock
//! button make the app inactive and then put it in the background; Control
//! Center and the notification shade make it inactive and active again
//! without ever reaching the background; an app ended from the switcher
//! gets nothing more after the background. Each arrives here as one
//! [`AppEvent`], and [`AppLifecycle::next`] answers with the new state and the
//! [`AppAction`]s the game takes, in order. Nothing else moves the place.
//!
//! The rules the actions keep:
//!
//! - Leaving the foreground releases held controls. The drive pauses unless
//!   the platform keeps playing its audio in the background.
//! - Reaching the background saves a checkpoint of the career and the drive
//!   in progress in case the system ends the app. Coming back puts the save back
//!   at the last stop, because the game's rule stays that a drive is saved
//!   only at a stop; the background save is there for the system, not the
//!   player.
//! - Coming back to the foreground reads the screen again, since whatever was
//!   being said when the player left was cut off.
//! - Sound that the system took (a call, an alarm, Siri) or the output that
//!   went away (headphones out) pauses the drive as leaving does.
//! - A run is tracked for problem reports only while the app is active.
//!   iOS can suspend a prewarmed launch out of sight, and an app starting
//!   to return can stop before it becomes active. Ending either run must
//!   not read as a crash the next time the player opens the game.
//! - Once the system says the app is ending, nothing after it is a return.
//!   Android ends an app swiped out of its recent apps screen by waking it
//!   to quit: SDL queues the quit and "terminating", then the four
//!   foreground events of the wake. Taken as a return, they read the screen
//!   to a player who just closed the game, and track the run again after
//!   the quit ended it, so the next start offers a problem report for a
//!   crash that never happened.
//!
//! A desktop window losing focus is not one of these events: the game keeps
//! running there.

/// Where the app is, as the platform reports it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AppPlace {
    /// Started, and not yet seen on screen: iOS may have started the app
    /// ahead of the player and can suspend it here without a word. The run
    /// is not tracked for problem reports until the app comes forward.
    Launching,
    /// In the foreground and taking touches.
    #[default]
    Active,
    /// Still on screen, but something is over it (a call, Control Center,
    /// the app switcher) or it is on its way to or from the background.
    Inactive,
    /// Off screen. The system may end the app here without a word.
    Background,
    /// The system said the app is ending. Nothing moves it again.
    Ending,
}

/// A platform notification about the app or its sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppEvent {
    /// iOS `willResignActive`, SDL `APP_WILLENTERBACKGROUND`.
    WillResignActive,
    /// iOS `didEnterBackground`, SDL `APP_DIDENTERBACKGROUND`.
    DidEnterBackground,
    /// iOS `willEnterForeground`, SDL `APP_WILLENTERFOREGROUND`.
    WillEnterForeground,
    /// iOS `didBecomeActive`, SDL `APP_DIDENTERFOREGROUND`.
    DidBecomeActive,
    /// The system took the sound: a call, an alarm, Siri.
    AudioInterruptionBegan,
    /// The system gave the sound back.
    AudioInterruptionEnded,
    /// The output the game was playing through went away: headphones out, a
    /// Bluetooth device off or out of range.
    OutputDeviceLost,
    /// SDL `APP_TERMINATING`: the system is ending the app (Android's
    /// activity destroyed, iOS `willTerminate`).
    WillTerminate,
}

/// What the game does on a transition, in the order given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppAction {
    /// Let go of every key, button and touch held.
    ReleaseControls,
    /// At the wheel, open the pause menu (as Escape does). Anywhere else,
    /// nothing: a menu is already still.
    PauseDrive,
    /// Write the career, with the drive in progress where it can be saved.
    SaveForBackground,
    /// Put the save back at the drive's last stop once the app is back.
    RestoreStopSave,
    /// The run counts as ended cleanly while it is away (problem reports).
    EndReportSession,
    /// The run is tracked again (problem reports).
    ResumeReportSession,
    /// Ask the system for the sound again.
    WakeAudio,
    /// Say the screen again: the pause menu from its title, a menu its
    /// focused row.
    ReadScreenAgain,
}

use AppAction::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackgroundDrive {
    Pause,
    ContinueWithAudio,
}

/// Where the app is, and whether the system holds its sound.
///
/// `sound_taken` is set by an interruption beginning, in any place, and
/// cleared when the app becomes active again or the interruption ends. It
/// decides who reads the screen after a call: iOS sends the interruption's
/// end before or after the app becomes active, or not at all (Apple does not
/// promise an end for every begin), so becoming active always reads, and an
/// end reads only when the app is active and the sound was still taken (an
/// alarm, where the app never left). Each return is read exactly once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppLifecycle {
    pub place: AppPlace,
    pub sound_taken: bool,
}

impl AppLifecycle {
    /// A phone app that started without being on screen yet; the run is
    /// tracked once it comes forward.
    pub fn launching() -> Self {
        Self {
            place: AppPlace::Launching,
            sound_taken: false,
        }
    }

    /// The state after `event`, and what to do about it.
    pub fn next(self, event: AppEvent) -> (Self, &'static [AppAction]) {
        self.next_with_background_drive(event, BackgroundDrive::Pause)
    }

    /// Apply a platform event using the platform's background driving policy.
    pub fn next_with_background_drive(
        self,
        event: AppEvent,
        background_drive: BackgroundDrive,
    ) -> (Self, &'static [AppAction]) {
        use AppEvent::*;
        if self.place == AppPlace::Ending {
            return (self, &[]);
        }
        let continuing = background_drive == BackgroundDrive::ContinueWithAudio;
        let active = self.place == AppPlace::Active;
        match event {
            AudioInterruptionBegan => {
                let next = Self {
                    sound_taken: true,
                    ..self
                };
                let actions: &'static [AppAction] = match self.place {
                    AppPlace::Active => &[ReleaseControls, PauseDrive],
                    AppPlace::Inactive if continuing => &[ReleaseControls, PauseDrive],
                    AppPlace::Background if continuing => {
                        &[ReleaseControls, PauseDrive, SaveForBackground]
                    }
                    _ => &[],
                };
                (next, actions)
            }
            AudioInterruptionEnded => {
                let next = Self {
                    sound_taken: false,
                    ..self
                };
                let actions: &'static [AppAction] = if active && self.sound_taken {
                    &[WakeAudio, ReadScreenAgain]
                } else {
                    &[WakeAudio]
                };
                (next, actions)
            }
            _ => {
                let (place, actions) = if continuing {
                    use AppPlace::*;
                    match (self.place, event) {
                        (Active, WillResignActive) => {
                            (Inactive, &[EndReportSession, ReleaseControls][..])
                        }
                        (Active, DidEnterBackground) => (
                            Background,
                            &[EndReportSession, ReleaseControls, SaveForBackground][..],
                        ),
                        (Inactive, OutputDeviceLost) => {
                            (Inactive, &[ReleaseControls, PauseDrive][..])
                        }
                        (Background, OutputDeviceLost) => (
                            Background,
                            &[ReleaseControls, PauseDrive, SaveForBackground][..],
                        ),
                        (Active | Inactive | Background, WillTerminate) => {
                            (Ending, &[EndReportSession, SaveForBackground][..])
                        }
                        _ => self.place.next(event),
                    }
                } else {
                    self.place.next(event)
                };
                let sound_taken = if event == DidBecomeActive && !active {
                    false
                } else {
                    self.sound_taken
                };
                (Self { place, sound_taken }, actions)
            }
        }
    }

    /// `status`: the place, and `sound_taken` while the system holds it.
    pub fn key(self) -> String {
        if self.sound_taken {
            format!("{}, sound_taken", self.place.key())
        } else {
            self.place.key().to_string()
        }
    }
}

impl AppPlace {
    /// The place after one of the four app events, and what to do about
    /// it. The sound's events belong to [`AppLifecycle::next`]; here they
    /// change nothing.
    pub fn next(self, event: AppEvent) -> (Self, &'static [AppAction]) {
        use AppEvent::*;
        use AppPlace::*;
        match (self, event) {
            // The first sight of an app started out of view: the run is
            // tracked from here, the sound session (refused while out of
            // view) is asked for again, and the screen is read. The game
            // skips that read when the first screen is still being read.
            (Launching, DidBecomeActive) => {
                (Active, &[ResumeReportSession, WakeAudio, ReadScreenAgain])
            }
            // Still out of view: nothing to save, and nothing tracked.
            (Launching, DidEnterBackground) => (Background, &[]),
            // Leaving: a call, Siri, Control Center, the switcher, the lock.
            (Active, WillResignActive) => {
                (Inactive, &[EndReportSession, ReleaseControls, PauseDrive])
            }
            // ... and on into the background.
            (Inactive, DidEnterBackground) => (Background, &[SaveForBackground]),
            // A background with no resign before it (a platform that skips
            // one): everything leaving does, at once.
            (Active, DidEnterBackground) => (
                Background,
                &[
                    ReleaseControls,
                    PauseDrive,
                    EndReportSession,
                    SaveForBackground,
                ],
            ),
            // Coming back from the background, which may still stop at
            // inactive (the switcher held open) before it is active.
            (Background, WillEnterForeground) => (Inactive, &[RestoreStopSave]),
            (Background, DidBecomeActive) => (
                Active,
                &[
                    ResumeReportSession,
                    RestoreStopSave,
                    WakeAudio,
                    ReadScreenAgain,
                ],
            ),
            // Back from inactive, whether or not it reached the background.
            (Inactive, DidBecomeActive) => {
                (Active, &[ResumeReportSession, WakeAudio, ReadScreenAgain])
            }
            // The output gone while playing: the drive pauses as it does
            // when the player leaves.
            (Active, OutputDeviceLost) => (Active, &[ReleaseControls, PauseDrive]),
            // Ending, from anywhere: the run ended cleanly, and stays ended.
            (_, WillTerminate) => (Ending, &[EndReportSession]),
            // Everything else repeats what the place already says, or is
            // news away from the foreground, where leaving already paused
            // the drive.
            _ => (self, &[]),
        }
    }

    /// The name `status` and `scenario` use.
    pub fn key(self) -> &'static str {
        match self {
            Self::Launching => "launching",
            Self::Active => "active",
            Self::Inactive => "inactive",
            Self::Background => "background",
            Self::Ending => "ending",
        }
    }
}

impl AppEvent {
    /// Every event, in the order [`AppEvent::key`] lists them.
    pub const ALL: [AppEvent; 8] = [
        AppEvent::WillResignActive,
        AppEvent::DidEnterBackground,
        AppEvent::WillEnterForeground,
        AppEvent::DidBecomeActive,
        AppEvent::AudioInterruptionBegan,
        AppEvent::AudioInterruptionEnded,
        AppEvent::OutputDeviceLost,
        AppEvent::WillTerminate,
    ];

    /// The name the agent server's `app_event` tool takes.
    pub fn key(self) -> &'static str {
        match self {
            Self::WillResignActive => "will_resign_active",
            Self::DidEnterBackground => "did_enter_background",
            Self::WillEnterForeground => "will_enter_foreground",
            Self::DidBecomeActive => "did_become_active",
            Self::AudioInterruptionBegan => "audio_interruption_began",
            Self::AudioInterruptionEnded => "audio_interruption_ended",
            Self::OutputDeviceLost => "output_device_lost",
            Self::WillTerminate => "will_terminate",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|event| event.key() == key)
    }

    /// The code the iOS bridge queues (`ios/ff_lifecycle.m`).
    pub fn from_code(code: i32) -> Option<Self> {
        usize::try_from(code)
            .ok()
            .and_then(|index| Self::ALL.get(index).copied())
    }
}

#[cfg(test)]
mod tests {
    use super::AppEvent::*;
    use super::AppPlace::*;
    use super::*;

    const NONE: &[AppAction] = &[];
    const LEAVE: &[AppAction] = &[ReleaseControls, PauseDrive];
    const RESIGN: &[AppAction] = &[EndReportSession, ReleaseControls, PauseDrive];
    const BACK: &[AppAction] = &[WakeAudio, ReadScreenAgain];
    const WAKE: &[AppAction] = &[WakeAudio];
    const SAVE: &[AppAction] = &[SaveForBackground];
    const LEAVE_AND_SAVE: &[AppAction] = &[
        ReleaseControls,
        PauseDrive,
        EndReportSession,
        SaveForBackground,
    ];
    const FOREGROUND: &[AppAction] = &[RestoreStopSave];
    const END: &[AppAction] = &[EndReportSession];
    const ACTIVATE: &[AppAction] = &[ResumeReportSession, WakeAudio, ReadScreenAgain];
    const BACK_FROM_BACKGROUND: &[AppAction] = &[
        ResumeReportSession,
        RestoreStopSave,
        WakeAudio,
        ReadScreenAgain,
    ];

    fn at(place: AppPlace, sound_taken: bool) -> AppLifecycle {
        AppLifecycle { place, sound_taken }
    }

    /// One row: where it was, the sound held, the event, where it goes,
    /// the sound held after, and the actions.
    type Row = (
        AppPlace,
        bool,
        AppEvent,
        AppPlace,
        bool,
        &'static [AppAction],
    );

    /// Every place, with the sound held and not, against every event.
    #[test]
    fn transition_table() {
        #[rustfmt::skip]
        let table: [Row; 80] = [
            (Launching, false, WillResignActive, Launching, false, NONE),
            (Launching, false, DidEnterBackground, Background, false, NONE),
            (Launching, false, WillEnterForeground, Launching, false, NONE),
            (Launching, false, DidBecomeActive, Active, false, ACTIVATE),
            (Launching, false, AudioInterruptionBegan, Launching, true, NONE),
            (Launching, false, AudioInterruptionEnded, Launching, false, WAKE),
            (Launching, false, OutputDeviceLost, Launching, false, NONE),
            (Launching, false, WillTerminate, Ending, false, END),
            (Launching, true, WillResignActive, Launching, true, NONE),
            (Launching, true, DidEnterBackground, Background, true, NONE),
            (Launching, true, WillEnterForeground, Launching, true, NONE),
            (Launching, true, DidBecomeActive, Active, false, ACTIVATE),
            (Launching, true, AudioInterruptionBegan, Launching, true, NONE),
            (Launching, true, AudioInterruptionEnded, Launching, false, WAKE),
            (Launching, true, OutputDeviceLost, Launching, true, NONE),
            (Launching, true, WillTerminate, Ending, true, END),
            (Active, false, WillResignActive, Inactive, false, RESIGN),
            (Active, false, DidEnterBackground, Background, false, LEAVE_AND_SAVE),
            (Active, false, WillEnterForeground, Active, false, NONE),
            (Active, false, DidBecomeActive, Active, false, NONE),
            (Active, false, AudioInterruptionBegan, Active, true, LEAVE),
            (Active, false, AudioInterruptionEnded, Active, false, WAKE),
            (Active, false, OutputDeviceLost, Active, false, LEAVE),
            (Active, false, WillTerminate, Ending, false, END),
            (Active, true, WillResignActive, Inactive, true, RESIGN),
            (Active, true, DidEnterBackground, Background, true, LEAVE_AND_SAVE),
            (Active, true, WillEnterForeground, Active, true, NONE),
            (Active, true, DidBecomeActive, Active, true, NONE),
            (Active, true, AudioInterruptionBegan, Active, true, LEAVE),
            (Active, true, AudioInterruptionEnded, Active, false, BACK),
            (Active, true, OutputDeviceLost, Active, true, LEAVE),
            (Active, true, WillTerminate, Ending, true, END),
            (Inactive, false, WillResignActive, Inactive, false, NONE),
            (Inactive, false, DidEnterBackground, Background, false, SAVE),
            (Inactive, false, WillEnterForeground, Inactive, false, NONE),
            (Inactive, false, DidBecomeActive, Active, false, ACTIVATE),
            (Inactive, false, AudioInterruptionBegan, Inactive, true, NONE),
            (Inactive, false, AudioInterruptionEnded, Inactive, false, WAKE),
            (Inactive, false, OutputDeviceLost, Inactive, false, NONE),
            (Inactive, false, WillTerminate, Ending, false, END),
            (Inactive, true, WillResignActive, Inactive, true, NONE),
            (Inactive, true, DidEnterBackground, Background, true, SAVE),
            (Inactive, true, WillEnterForeground, Inactive, true, NONE),
            (Inactive, true, DidBecomeActive, Active, false, ACTIVATE),
            (Inactive, true, AudioInterruptionBegan, Inactive, true, NONE),
            (Inactive, true, AudioInterruptionEnded, Inactive, false, WAKE),
            (Inactive, true, OutputDeviceLost, Inactive, true, NONE),
            (Inactive, true, WillTerminate, Ending, true, END),
            (Background, false, WillResignActive, Background, false, NONE),
            (Background, false, DidEnterBackground, Background, false, NONE),
            (Background, false, WillEnterForeground, Inactive, false, FOREGROUND),
            (Background, false, DidBecomeActive, Active, false, BACK_FROM_BACKGROUND),
            (Background, false, AudioInterruptionBegan, Background, true, NONE),
            (Background, false, AudioInterruptionEnded, Background, false, WAKE),
            (Background, false, OutputDeviceLost, Background, false, NONE),
            (Background, false, WillTerminate, Ending, false, END),
            (Background, true, WillResignActive, Background, true, NONE),
            (Background, true, DidEnterBackground, Background, true, NONE),
            (Background, true, WillEnterForeground, Inactive, true, FOREGROUND),
            (Background, true, DidBecomeActive, Active, false, BACK_FROM_BACKGROUND),
            (Background, true, AudioInterruptionBegan, Background, true, NONE),
            (Background, true, AudioInterruptionEnded, Background, false, WAKE),
            (Background, true, OutputDeviceLost, Background, true, NONE),
            (Background, true, WillTerminate, Ending, true, END),
            (Ending, false, WillResignActive, Ending, false, NONE),
            (Ending, false, DidEnterBackground, Ending, false, NONE),
            (Ending, false, WillEnterForeground, Ending, false, NONE),
            (Ending, false, DidBecomeActive, Ending, false, NONE),
            (Ending, false, AudioInterruptionBegan, Ending, false, NONE),
            (Ending, false, AudioInterruptionEnded, Ending, false, NONE),
            (Ending, false, OutputDeviceLost, Ending, false, NONE),
            (Ending, false, WillTerminate, Ending, false, NONE),
            (Ending, true, WillResignActive, Ending, true, NONE),
            (Ending, true, DidEnterBackground, Ending, true, NONE),
            (Ending, true, WillEnterForeground, Ending, true, NONE),
            (Ending, true, DidBecomeActive, Ending, true, NONE),
            (Ending, true, AudioInterruptionBegan, Ending, true, NONE),
            (Ending, true, AudioInterruptionEnded, Ending, true, NONE),
            (Ending, true, OutputDeviceLost, Ending, true, NONE),
            (Ending, true, WillTerminate, Ending, true, NONE),
        ];
        for (place, taken, event, to, to_taken, actions) in table {
            assert_eq!(
                at(place, taken).next(event),
                (at(to, to_taken), actions),
                "{place:?} (sound taken {taken}) + {event:?}"
            );
        }
        for place in [Launching, Active, Inactive, Background, Ending] {
            for taken in [false, true] {
                for event in AppEvent::ALL {
                    assert!(
                        table
                            .iter()
                            .any(|row| row.0 == place && row.1 == taken && row.2 == event),
                        "{place:?} (sound taken {taken}) + {event:?} is missing"
                    );
                }
            }
        }
    }

    #[test]
    fn background_audio_policy_keeps_driving_until_sound_is_lost() {
        const RELEASE: &[AppAction] = &[EndReportSession, ReleaseControls];
        const SAVE_AND_RELEASE: &[AppAction] =
            &[EndReportSession, ReleaseControls, SaveForBackground];
        const PAUSE_AND_SAVE: &[AppAction] = &[ReleaseControls, PauseDrive, SaveForBackground];
        const SAVE_AND_END: &[AppAction] = &[EndReportSession, SaveForBackground];
        let table: &[Row] = &[
            (Active, false, WillResignActive, Inactive, false, RELEASE),
            (Inactive, false, DidEnterBackground, Background, false, SAVE),
            (
                Active,
                false,
                DidEnterBackground,
                Background,
                false,
                SAVE_AND_RELEASE,
            ),
            (
                Inactive,
                false,
                AudioInterruptionBegan,
                Inactive,
                true,
                LEAVE,
            ),
            (
                Background,
                false,
                AudioInterruptionBegan,
                Background,
                true,
                PAUSE_AND_SAVE,
            ),
            (
                Background,
                false,
                OutputDeviceLost,
                Background,
                false,
                PAUSE_AND_SAVE,
            ),
            (
                Background,
                true,
                AudioInterruptionEnded,
                Background,
                false,
                WAKE,
            ),
            (
                Background,
                false,
                WillEnterForeground,
                Inactive,
                false,
                FOREGROUND,
            ),
            (Inactive, false, DidBecomeActive, Active, false, ACTIVATE),
            (
                Background,
                false,
                WillTerminate,
                Ending,
                false,
                SAVE_AND_END,
            ),
            (Ending, false, DidBecomeActive, Ending, false, NONE),
        ];
        for &(place, taken, event, to, to_taken, actions) in table {
            assert_eq!(
                at(place, taken)
                    .next_with_background_drive(event, BackgroundDrive::ContinueWithAudio),
                (at(to, to_taken), actions),
                "{place:?} + {event:?}"
            );
        }
    }

    /// Runs a sequence of events from active, gathering every action.
    fn run(events: &[AppEvent]) -> (AppLifecycle, Vec<AppAction>) {
        let mut state = AppLifecycle::default();
        let mut done = Vec::new();
        for &event in events {
            let (next, actions) = state.next(event);
            state = next;
            done.extend_from_slice(actions);
        }
        (state, done)
    }

    fn count(actions: &[AppAction], action: AppAction) -> usize {
        actions.iter().filter(|a| **a == action).count()
    }

    #[test]
    fn a_call_or_the_lock_button_pauses_saves_and_comes_back_read() {
        let (state, actions) = run(&[
            WillResignActive,
            DidEnterBackground,
            WillEnterForeground,
            DidBecomeActive,
        ]);
        assert_eq!(state, AppLifecycle::default());
        assert_eq!(
            actions,
            [
                EndReportSession,
                ReleaseControls,
                PauseDrive,
                SaveForBackground,
                RestoreStopSave,
                ResumeReportSession,
                WakeAudio,
                ReadScreenAgain,
            ]
        );
    }

    #[test]
    fn control_center_pauses_without_a_save() {
        let (state, actions) = run(&[WillResignActive, DidBecomeActive]);
        assert_eq!(state, AppLifecycle::default());
        assert_eq!(
            actions,
            [
                EndReportSession,
                ReleaseControls,
                PauseDrive,
                ResumeReportSession,
                WakeAudio,
                ReadScreenAgain,
            ]
        );
    }

    #[test]
    fn an_interrupted_return_does_not_track_a_run() {
        let (state, actions) = run(&[
            WillResignActive,
            DidEnterBackground,
            WillEnterForeground,
            WillResignActive,
            DidEnterBackground,
        ]);
        assert_eq!(state.place, Background);
        assert_eq!(count(&actions, EndReportSession), 1);
        assert_eq!(count(&actions, ResumeReportSession), 0);
        assert_eq!(state.next(DidBecomeActive).1, BACK_FROM_BACKGROUND);
    }

    /// A call, in every order iOS may send its pieces, and with the end
    /// missing: one pause and exactly one reading on the way back.
    #[test]
    fn a_call_is_read_once_on_return_in_every_order() {
        let orders: [&[AppEvent]; 7] = [
            &[
                AudioInterruptionBegan,
                WillResignActive,
                DidBecomeActive,
                AudioInterruptionEnded,
            ],
            &[
                AudioInterruptionBegan,
                WillResignActive,
                AudioInterruptionEnded,
                DidBecomeActive,
            ],
            &[
                WillResignActive,
                AudioInterruptionBegan,
                DidBecomeActive,
                AudioInterruptionEnded,
            ],
            &[
                WillResignActive,
                AudioInterruptionBegan,
                AudioInterruptionEnded,
                DidBecomeActive,
            ],
            // No end at all.
            &[WillResignActive, AudioInterruptionBegan, DidBecomeActive],
            // Through the background.
            &[
                WillResignActive,
                AudioInterruptionBegan,
                DidEnterBackground,
                WillEnterForeground,
                DidBecomeActive,
                AudioInterruptionEnded,
            ],
            // An alarm: the app never leaves.
            &[AudioInterruptionBegan, AudioInterruptionEnded],
        ];
        for events in orders {
            let (state, actions) = run(events);
            assert_eq!(
                count(&actions, ReadScreenAgain),
                1,
                "{events:?}: {actions:?}"
            );
            assert!(count(&actions, PauseDrive) >= 1, "{events:?}");
            assert_eq!(state, AppLifecycle::default(), "{events:?}");
        }
    }

    /// Swiped out of Android's recent apps: SDL queues the quit's
    /// "terminating" ahead of the foreground events of the wake it ends
    /// the app with. The run stays ended and nothing is read.
    #[test]
    fn an_app_ended_from_the_recent_apps_screen_never_comes_back() {
        let (state, actions) = run(&[
            WillResignActive,
            DidEnterBackground,
            WillTerminate,
            WillEnterForeground,
            DidBecomeActive,
        ]);
        assert_eq!(state.place, Ending);
        assert_eq!(count(&actions, ResumeReportSession), 0);
        assert_eq!(count(&actions, ReadScreenAgain), 0);
        assert_eq!(actions.last(), Some(&EndReportSession));
    }

    /// Started by iOS ahead of the player and suspended out of view: the
    /// run is never tracked, so its end is not offered as a crash. Opened
    /// later, it is tracked from the first sight and read once.
    #[test]
    fn a_run_started_out_of_view_is_tracked_from_its_first_sight() {
        let from_launch = |events: &[AppEvent]| {
            let mut state = AppLifecycle::launching();
            let mut done = Vec::new();
            for &event in events {
                let (next, actions) = state.next(event);
                state = next;
                done.extend_from_slice(actions);
            }
            (state, done)
        };
        let (state, actions) = from_launch(&[]);
        assert_eq!(state.key(), "launching");
        assert!(actions.is_empty());

        let (state, actions) = from_launch(&[WillEnterForeground, WillResignActive]);
        assert_eq!(state.key(), "launching");
        assert!(actions.is_empty());

        let (state, actions) = from_launch(&[DidBecomeActive]);
        assert_eq!(state, AppLifecycle::default());
        assert_eq!(actions, [ResumeReportSession, WakeAudio, ReadScreenAgain]);
        // SDL and the iOS bridge can both report the first activation.
        let (_, actions) = from_launch(&[DidBecomeActive, DidBecomeActive]);
        assert_eq!(count(&actions, ResumeReportSession), 1);
        assert_eq!(count(&actions, ReadScreenAgain), 1);

        let (state, actions) = from_launch(&[WillEnterForeground, DidBecomeActive]);
        assert_eq!(state, AppLifecycle::default());
        assert_eq!(count(&actions, ResumeReportSession), 1);
        assert_eq!(count(&actions, ReadScreenAgain), 1);
        assert_eq!(count(&actions, SaveForBackground), 0);
    }

    #[test]
    fn a_background_with_no_resign_still_pauses_first() {
        let (state, actions) = run(&[DidEnterBackground]);
        assert_eq!(state.place, Background);
        assert_eq!(actions[..2], [ReleaseControls, PauseDrive]);
    }

    #[test]
    fn status_names_the_sound_taken() {
        assert_eq!(AppLifecycle::default().key(), "active");
        assert_eq!(at(Inactive, true).key(), "inactive, sound_taken");
    }

    #[test]
    fn event_names_and_codes_round_trip() {
        for (code, event) in AppEvent::ALL.into_iter().enumerate() {
            assert_eq!(AppEvent::from_key(event.key()), Some(event));
            assert_eq!(AppEvent::from_code(code as i32), Some(event));
        }
        assert_eq!(AppEvent::from_code(-1), None);
        assert_eq!(AppEvent::from_code(8), None);
        assert_eq!(AppEvent::from_key("resume"), None);
    }
}
