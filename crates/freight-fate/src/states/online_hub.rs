//! The Online menu: every online feature in one place on the main menu
//! (port of `freight_fate/states/online_hub.py`).
//!
//! These items used to live in Settings under an Online category, which buried
//! actions a player reaches for by name -- "restore my save on this new
//! computer", "who is hauling right now" -- behind a settings hunt. The hub
//! keeps each consent toggle next to the account item that gives it meaning,
//! and the drivers board sits first because viewing it shares nothing.
//!
//! Toggles keep the Settings adjust model (Enter or Right changes forward,
//! Left changes backward) so nothing moves under a player's fingers; action
//! rows ignore Left and Right the same way the old category did.

use crate::app::GameContext;
use crate::cloud_saves::{check_account_connection, AccountConnection};
use crate::impl_state_for_menu;
use crate::online_presence::{base_url, setup_page_url, OnlineIdentity};
use crate::states::account_achievements::AccountAchievementsState;
use crate::states::base::default_handle_event;
use crate::states::base::{InputEvent, Key, Label, Menu, MenuCore, MenuItem};
use crate::states::cloud_save_states::{CloudBackupConsentState, CloudBackupState};
use crate::states::newspaper::{NewspaperState, OpenedFrom, NEWSPAPER_HELP, NEWSPAPER_LABEL};
use crate::states::online_states::{
    current_guest, identity_store, load_identity, online_transport, open_url, run_worker,
    DriverDirectoryState, DriverProfileState, DriversOnlineState, GuestNameState, GuestSetupState,
    Mailbox, OnlineSetupState, ProfileSharingSyncState,
};

pub struct OnlineHubState {
    pub menu: MenuCore<Self>,
    /// Whether the last build put the Newspaper row in, at
    /// [`Self::NEWSPAPER_ROW`]. Read by `adjust_row`, so the toggles below it
    /// answer from their own rows whether it is there or not.
    newspaper_row: bool,
    guest_account_check: Option<Mailbox<(OnlineIdentity, AccountConnection)>>,
    pub threaded: bool,
}

impl Default for OnlineHubState {
    fn default() -> Self {
        Self {
            menu: MenuCore::new(Self::TITLE).with_intro_help(Self::INTRO_HELP),
            newspaper_row: false,
            guest_account_check: None,
            threaded: true,
        }
    }
}

impl OnlineHubState {
    pub const TITLE: &'static str = "Online";
    /// The Newspaper row's place: with the other things to read that share
    /// nothing, after the duty notice that belongs to the list above it.
    const NEWSPAPER_ROW: usize = 3;
    pub const INTRO_HELP: &'static str =
        "Enter opens an item or changes a setting to its next value. Right also moves it \
         forward, Left backward. Escape goes back. Drivers on duty, the Driver directory, the duty \
         notices, and Account achievements work without connecting. Drive online as a guest \
         puts you on the board with no account. The rest needs an orinks.net account. \
         Everything you share can be turned off again.";

    /// `OnlineHubState(ctx)`.
    pub fn new(_ctx: &mut GameContext) -> Self {
        Self::default()
    }

    fn on_off(value: bool) -> &'static str {
        if value {
            "on"
        } else {
            "off"
        }
    }

    fn adjust_row(&mut self, ctx: &mut GameContext, direction: i64) {
        // The board, directory, achievements, your profile, account setup,
        // setup page, and restore rows are actions, so left/right does
        // nothing there instead of changing a nearby toggle. This list is
        // positional: a row added to build_items has to be added here at the
        // same index, or every toggle below it starts answering for its
        // neighbour.
        let index = match self.menu.index {
            index if self.newspaper_row && index == Self::NEWSPAPER_ROW => return,
            index if self.newspaper_row && index > Self::NEWSPAPER_ROW => index - 1,
            index => index,
        };
        match index {
            2 => self.toggle_duty_notifications(ctx, direction),
            5 => self.toggle_online_services(ctx, direction),
            9 => self.toggle_online_presence(ctx, direction),
            10 => self.toggle_cloud_saves(ctx, direction),
            11 if ctx.settings.cloud_saves => self.toggle_cloud_resume(ctx),
            index
                if index == 12 + usize::from(ctx.settings.cloud_saves)
                    && !crate::device::phone() =>
            {
                self.toggle_discord_presence(ctx, direction)
            }
            _ => {}
        }
    }

    fn announce(&mut self, ctx: &mut GameContext) {
        self.refresh(ctx, true);
        if let Err(e) = ctx.settings.save() {
            log::warn!("Could not save settings: {e}");
        }
        ctx.audio.play("ui/menu_select");
        self.speak_current(ctx);
    }

    fn drivers_board(&mut self, ctx: &mut GameContext) {
        let board = DriversOnlineState::new(ctx);
        ctx.push_state(board);
    }

    fn driver_directory(&mut self, ctx: &mut GameContext) {
        let directory = DriverDirectoryState::new(ctx);
        ctx.push_state(directory);
    }

    /// Toggle the spoken notice when another driver goes on or off duty.
    fn toggle_duty_notifications(&mut self, ctx: &mut GameContext, _direction: i64) {
        ctx.settings.duty_notifications = !ctx.settings.duty_notifications;
        ctx.apply_duty_notifications();
        self.announce(ctx);
    }

    fn account_achievements(&mut self, ctx: &mut GameContext) {
        ctx.push_state(AccountAchievementsState::new());
    }

    /// The player's own public profile, through the same screen a driver on
    /// the drivers list opens: what other players hear about them.
    fn your_profile(&mut self, ctx: &mut GameContext) {
        if current_guest().is_some() {
            ctx.say(
                "Your profile needs an orinks.net account. Choose Connect an orinks.net account \
                 first.",
            );
            return;
        }
        let Some(identity) = load_identity() else {
            ctx.say(
                "Your profile needs your orinks.net account. Choose Set up orinks.net account \
                 first.",
            );
            return;
        };
        let profile = DriverProfileState::new(ctx, &identity.driver_id, None, true);
        ctx.push_state(profile);
    }

    /// Toggle the master online services switch.
    ///
    /// When turned off all online features stop immediately. Individual
    /// toggle values are preserved so re-enabling restores the previous
    /// configuration without re-setting each service.
    fn toggle_online_services(&mut self, ctx: &mut GameContext, _direction: i64) {
        ctx.settings.online_services = !ctx.settings.online_services;
        if let Err(e) = ctx.settings.save() {
            log::warn!("Could not save settings: {e}");
        }
        // Both directions walk the same list: every live service re-reads the
        // master switch and stands down or reconnects to match.
        ctx.apply_presence();
        ctx.apply_online_presence();
        ctx.apply_duty_notifications();
        ctx.apply_cloud_saves();
        ctx.apply_newspaper();
        self.announce(ctx);
    }

    /// No driver yet: go online as a guest. A guest: hear and change the
    /// guest name. An account: check whether the saved sign-in still works.
    fn guest_row(&mut self, ctx: &mut GameContext) {
        if current_guest().is_some() {
            let names = GuestNameState::new(ctx);
            ctx.push_state(names);
        } else if let Some(identity) = load_identity() {
            ctx.say("Checking whether this computer is still signed in to orinks.net.");
            if self.guest_account_check.is_some() {
                return;
            }
            let outcome = Mailbox::new();
            let result = outcome.clone();
            let transport = online_transport();
            let worker = run_worker(self.threaded, "guest-account-check", move || {
                let status = check_account_connection(&identity, transport.as_ref());
                result.post((identity, status));
            });
            if self.threaded && worker.is_none() {
                ctx.say("Could not check your orinks.net sign-in. Try again.");
            } else {
                self.guest_account_check = Some(outcome);
            }
        } else {
            let guest = GuestSetupState::new(ctx);
            ctx.push_state(guest);
        }
    }

    fn finish_guest_account_check(
        &mut self,
        ctx: &mut GameContext,
        identity: &OnlineIdentity,
        status: AccountConnection,
    ) {
        match status {
            AccountConnection::Connected => {
                ctx.say("Your orinks.net account is connected, so there's no guest driver.");
            }
            AccountConnection::Unconfirmed => {
                ctx.say("Could not check your orinks.net sign-in. Try again.");
            }
            AccountConnection::Rejected => match identity_store().forget_if_current(identity) {
                Ok(true) => {
                    ctx.adopt_online_identity(None);
                    self.refresh(ctx, true);
                    ctx.say("orinks.net no longer accepts this sign-in. Choose Drive online as a guest, or set up your account again.");
                }
                Ok(false) => {}
                Err(e) => {
                    log::warn!("Could not remove the rejected sign-in: {e}");
                    ctx.say("Could not remove the old sign-in from this computer. Try again.");
                }
            },
        }
    }

    fn guest_label() -> String {
        match current_guest() {
            Some(guest) => format!("Guest name: {}", guest.display_name),
            None if load_identity().is_some() => "Guest driver: off, account connected".to_string(),
            None => "Drive online as a guest".to_string(),
        }
    }

    fn online_account_setup(&mut self, ctx: &mut GameContext) {
        let setup = OnlineSetupState::new(ctx);
        ctx.push_state(setup);
    }

    fn open_setup_page(&mut self, ctx: &mut GameContext) {
        if let Some(clipboard_note) = open_account_page(ctx, &setup_page_url()) {
            ctx.say(&format!(
                "Opening your driver setup page in your browser.{clipboard_note}"
            ));
        }
    }

    fn toggle_online_presence(&mut self, ctx: &mut GameContext, _direction: i64) {
        if load_identity().is_none() {
            // Not set up yet: the spoken disclosure and browser confirmation
            // happen in the setup state; it flips the setting on success.
            // The setting alone shares nothing without an identity.
            let setup = OnlineSetupState::new(ctx);
            ctx.push_state(setup);
            return;
        }
        let target = if ctx.settings.profile_sharing_pending_off {
            false
        } else {
            !ctx.settings.online_presence
        };
        let sync = ProfileSharingSyncState::new(ctx, target);
        ctx.push_state(sync);
    }

    fn toggle_cloud_saves(&mut self, ctx: &mut GameContext, _direction: i64) {
        if current_guest().is_some() {
            ctx.say(
                "Cloud backup needs an orinks.net account. Choose Connect an orinks.net account.",
            );
            return;
        }
        if load_identity().is_none() {
            // Cloud backup rides the same account credentials as the board;
            // without them the setting would be inert, so point at the setup
            // item instead of flipping a switch that does nothing.
            ctx.say(
                "Cloud backup needs your orinks.net account. Choose Set up orinks.net account \
                 first.",
            );
            return;
        }
        if !ctx.settings.cloud_saves {
            let consent = CloudBackupConsentState::new(ctx);
            ctx.push_state(consent);
            return;
        }
        ctx.settings.cloud_saves = false;
        if let Err(e) = ctx.settings.save() {
            log::warn!("Could not save settings: {e}");
        }
        ctx.apply_cloud_saves();
        self.announce(ctx);
    }

    fn toggle_cloud_resume(&mut self, ctx: &mut GameContext) {
        ctx.settings.cloud_resume = !ctx.settings.cloud_resume;
        ctx.apply_cloud_saves();
        self.announce(ctx);
    }

    /// Careers whose backups are stopped until a copy is chosen.
    ///
    /// Never fails: this feeds a menu label that is spoken on every pass
    /// through the Online menu, and a cloud service that is off, missing or
    /// mid-start must cost the player a menu, not the menu itself.
    pub fn waiting_conflicts(ctx: &GameContext) -> Vec<String> {
        ctx.cloud_saves_service().conflicts().into_keys().collect()
    }

    fn cloud_backup_label(ctx: &GameContext) -> String {
        let waiting = Self::waiting_conflicts(ctx);
        if waiting.is_empty() {
            return "Restore a cloud backup".to_string();
        }
        if waiting.len() == 1 {
            // Name the career: with several backed up, "a career" sends the
            // player looking for which one.
            return format!(
                "Restore a cloud backup. {} is waiting for you to \
                 choose which copy to keep",
                waiting[0]
            );
        }
        format!(
            "Restore a cloud backup. {} careers are waiting for \
             you to choose which copy to keep",
            waiting.len()
        )
    }

    fn cloud_backup_help(ctx: &GameContext) -> String {
        let base = if crate::device::phone() {
            "The careers backed up to your orinks.net account, to bring one onto this \
             device."
        } else {
            "The careers backed up to your orinks.net account, to bring one onto this \
             computer."
        };
        if Self::waiting_conflicts(ctx).is_empty() {
            return base.to_string();
        }
        // Say the consequence before the instruction: the reason to open a
        // row named "Restore" when you want to keep your own save is that
        // nothing backs up until you do, and that is what a player needs to
        // hear to override the name.
        if crate::device::phone() {
            return format!(
                "Open this to choose which copy to keep. A career here changed on \
                 another device, and it is not backing up until you \
                 pick. Choosing this device's save keeps what you have played \
                 and sends it up. Nothing is overwritten until you choose. {base}"
            );
        }
        format!(
            "Open this to choose which copy to keep. A career here changed on \
             another computer, and it is not backing up until you \
             pick. Choosing this computer's save keeps what you have played \
             and sends it up. Nothing is overwritten until you choose. {base}"
        )
    }

    fn cloud_backup_menu(&mut self, ctx: &mut GameContext) {
        if current_guest().is_some() {
            ctx.say(
                "Cloud backup needs an orinks.net account. Choose Connect an orinks.net account.",
            );
            return;
        }
        let backup = CloudBackupState::new(ctx);
        ctx.push_state(backup);
    }

    fn toggle_discord_presence(&mut self, ctx: &mut GameContext, _direction: i64) {
        ctx.settings.discord_presence = !ctx.settings.discord_presence;
        ctx.apply_presence();
        self.announce(ctx);
    }
}

impl Menu for OnlineHubState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let mut items = vec![
            MenuItem::new("Drivers on duty", |s: &mut Self, ctx| s.drivers_board(ctx)).help(
                "Who is hauling right now on orinks.net. Viewing the list shares nothing \
                 about you.",
            ),
            // Right under the list of who is out now: everyone who could be.
            MenuItem::new("Driver directory", |s: &mut Self, ctx| {
                s.driver_directory(ctx)
            })
            .help(
                "Every driver with a public profile, on duty or not, and when each was \
                     last on duty. Enter on a driver reads their profile. Viewing it shares \
                     nothing about you.",
            )
            .touch_help(
                "Every driver with a public profile, on duty or not, and when each was \
                 last on duty. Double tap a driver to read their profile. Viewing it shares \
                 nothing about you.",
            ),
            // Right under the list it watches. Off by default: a line that
            // arrives unasked while the player is driving is theirs to turn
            // on, and each player who does costs the site one cached read of
            // the list a minute.
            MenuItem::new(
                Label::dynamic(|_: &Self, ctx| {
                    format!(
                        "Say when drivers go on or off duty: {}",
                        Self::on_off(ctx.settings.duty_notifications)
                    )
                }),
                |s: &mut Self, ctx| s.toggle_duty_notifications(ctx, 1),
            )
            .help(
                "A line like Road Star is on duty, heard anywhere in the game. It checks the \
                 public drivers list about once a minute, needs no account, and shares \
                 nothing about you.",
            ),
            MenuItem::new("Account achievements", |s: &mut Self, ctx| {
                s.account_achievements(ctx)
            })
            .help(if crate::device::phone() {
                "Achievements earned across every career on this device. The main \
                 menu's Achievements is per career."
            } else {
                "Achievements earned across every career on this installation. The main \
                 menu's Achievements is per career."
            }),
            MenuItem::new("Your profile", |s: &mut Self, ctx| s.your_profile(ctx)).help(
                "Your public driver profile, read the way any player hears it from the \
                 drivers list. Needs your orinks.net account and Profile sharing on.",
            ),
            // This line's master switch survives the move into the hub: one
            // row that stands every orinks.net and sharing service down (or
            // back up) without losing the individual consents beneath it.
            MenuItem::new(
                Label::dynamic(|_: &Self, ctx| {
                    format!(
                        "Online services: {}",
                        Self::on_off(ctx.settings.online_services)
                    )
                }),
                |s: &mut Self, ctx| s.toggle_online_services(ctx, 1),
            )
            .help(if crate::device::phone() {
                "Master switch for the orinks.net and sharing services. Off stops the drivers \
                 list, profile sharing, cloud backup and station suggestions without losing \
                 their settings. Live weather, traffic, and parking have their own toggles \
                 under Settings."
            } else {
                "Master switch for the orinks.net and sharing services. Off stops the drivers \
                 list, profile sharing, cloud backup, station suggestions, and Discord \
                 presence without losing their settings. Live weather, traffic, and parking have their \
                 own toggles under Settings."
            }),
            MenuItem::new(
                Label::dynamic(|_: &Self, _| {
                    if current_guest().is_some() {
                        "Connect an orinks.net account".to_string()
                    } else if load_identity().is_some() {
                        "orinks.net account: connected".to_string()
                    } else {
                        "Set up orinks.net account".to_string()
                    }
                }),
                |s: &mut Self, ctx| s.online_account_setup(ctx),
            )
            .help(if crate::device::phone() {
                "Connects the game to your orinks.net account, which turns Profile sharing on \
                 and starts backing your careers up. Each has its own item on this menu. \
                 Driver name and signed-in devices are on Open my driver setup page."
            } else {
                "Connects the game to your orinks.net account, which turns Profile sharing on \
                 and starts backing your careers up. Each has its own item on this menu. \
                 Driver name and signed-in computers are on Open my driver setup page."
            }),
            // Always here, so the rows below keep their places (adjust_row).
            MenuItem::new(Label::dynamic(|_: &Self, _| Self::guest_label()), |s: &mut Self, ctx| {
                s.guest_row(ctx)
            })
            .help(Label::dynamic(|_: &Self, _| {
                if current_guest().is_some() {
                    "Hear your guest name or ask orinks.net for a new one.".to_string()
                } else if load_identity().is_some() {
                    "Check whether this computer is still signed in to orinks.net.".to_string()
                } else {
                    "Puts you on the drivers board under a name orinks.net picks, with no \
                     account. A profile and cloud backup need an account."
                        .to_string()
                }
            })),
            // Deliberately its own row rather than a job the account row does
            // once connected: that row is also the way back in when
            // orinks.net stops accepting this computer, which is exactly when
            // a player needs to re-activate rather than browse. Keeping both
            // available means the spoken recovery advice (cloud_saves
            // AUTH_HELP) still names something that works, and the row never
            // changes what it does under a player's fingers.
            MenuItem::new("Open my driver setup page", |s: &mut Self, ctx| {
                s.open_setup_page(ctx)
            })
            .help(if crate::device::phone() {
                "Opens your orinks.net driver setup page in a browser, for your driver name, \
                 profile sharing, and the devices signed in to your account."
            } else {
                "Opens your orinks.net driver setup page in a browser, for your driver name, \
                 profile sharing, and the computers signed in to your account."
            }),
            MenuItem::new(
                // The identity check lives INSIDE the label so it is
                // fresh on every read: a captured build-time value went
                // stale the moment setup completed (or the identity file
                // changed on disk) and misreported "on" while dormant.
                Label::dynamic(|_: &Self, ctx| {
                    if load_identity().is_none() {
                        return "Profile sharing: not set up".to_string();
                    }
                    if ctx.settings.profile_sharing_pending_off {
                        "Profile sharing: turning off".to_string()
                    } else {
                        format!(
                            "Profile sharing: {}",
                            Self::on_off(ctx.settings.online_presence)
                        )
                    }
                }),
                |s: &mut Self, ctx| s.toggle_online_presence(ctx, 1),
            )
            .help(
                "One public setting for your driver profile, official achievements, automatic \
                 road-journal posts, the updates feed, and on-duty activity. Public statistics \
                 include lifetime earnings, never the money you currently have. Nothing is \
                 shared until an account is set up. Cloud backups stay private.",
            ),
            MenuItem::new(
                Label::dynamic(|_: &Self, ctx| {
                    if load_identity().is_some() {
                        format!(
                            "Back up saves to your orinks.net account: {}",
                            Self::on_off(ctx.settings.cloud_saves)
                        )
                    } else {
                        "Back up saves to your orinks.net account: not set up".to_string()
                    }
                }),
                |s: &mut Self, ctx| s.toggle_cloud_saves(ctx, 1),
            )
            .help(if crate::device::phone() {
                "Uploads each saved career to your orinks.net account, to restore on another \
                 device. Backups are private and never public downloads. Comes on when you \
                 connect the account. Public profile statistics are read from these backups, \
                 so turning this off empties them."
            } else {
                "Uploads each saved career to your orinks.net account, to restore on another \
                 computer. Backups are private and never public downloads. Comes on when you \
                 connect the account. Public profile statistics are read from these backups, \
                 so turning this off empties them."
            }),
            MenuItem::new(
                // Dynamic, because a career stops backing up entirely until
                // someone picks which copy wins, and this row is the only
                // place that choice can be made. Under the bare name a player who wants
                // to KEEP what he has just played reads "Restore" as "replace
                // my career with the cloud one" and arrows straight past the
                // thing that would unblock him -- Brandon (armstrong445) did
                // exactly that, landing on this row five times across twenty
                // minutes without opening it, and signed out and re-activated
                // instead, which cannot clear a conflict (2026-08-15). The
                // waiting decision now says itself, on the row.
                Label::dynamic(|_: &Self, ctx| Self::cloud_backup_label(ctx)),
                |s: &mut Self, ctx| s.cloud_backup_menu(ctx),
            )
            .help(Label::dynamic(|_: &Self, ctx| Self::cloud_backup_help(ctx))),
        ];
        // Discord has no presence to set on a phone.
        if !crate::device::phone() {
            items.push(
                MenuItem::new(
                    Label::dynamic(|_: &Self, ctx| {
                        format!(
                            "Discord presence: {}",
                            Self::on_off(ctx.settings.discord_presence)
                        )
                    }),
                    |s: &mut Self, ctx| s.toggle_discord_presence(ctx, 1),
                )
                .help(
                    "Shows broad activity in Discord, like driving or resting, never saves or \
                     personal details. Needs Discord running, no driver profile needed.",
                ),
            );
        }
        items.push(
            MenuItem::new("Delete account", |_s: &mut Self, ctx| {
                ctx.push_state(ConfirmAccountDeletionState::new());
            })
            .help("Start deleting your orinks.net account and cloud backups."),
        );
        items.push(MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx)));
        if ctx.settings.cloud_saves {
            items.insert(11, MenuItem::new(
                Label::dynamic(|_: &Self, ctx| format!("Resume careers from other devices: {}", Self::on_off(ctx.settings.cloud_resume))),
                |s: &mut Self, ctx| s.toggle_cloud_resume(ctx),
            ).help("Checks for newer progress when you return to the main menu. Restore each career here once first; conflicting saves need your choice in Cloud backup."));
        }
        // Only while the game holds an issue the site published.
        self.newspaper_row = ctx.services.newspaper.holding();
        if self.newspaper_row {
            items.insert(
                Self::NEWSPAPER_ROW,
                MenuItem::new(NEWSPAPER_LABEL, |_s: &mut Self, ctx: &mut GameContext| {
                    if let Some(state) = NewspaperState::open(ctx, OpenedFrom::OnlineMenu) {
                        ctx.push_state(state);
                    }
                })
                .help(NEWSPAPER_HELP),
            );
        }
        items
    }

    fn update(&mut self, ctx: &mut GameContext, dt: f64) {
        ctx.update_music_rotation(dt);
        if let Some((identity, status)) = self.guest_account_check.as_ref().and_then(Mailbox::take)
        {
            self.guest_account_check = None;
            self.finish_guest_account_check(ctx, &identity, status);
        }
    }

    fn handle_event(&mut self, ctx: &mut GameContext, event: &InputEvent) {
        match event.key_down() {
            Some((Key::Right, _, _)) => self.adjust_row(ctx, 1),
            Some((Key::Left, _, _)) => self.adjust_row(ctx, -1),
            _ => default_handle_event(self, ctx, event),
        }
    }

    /// D-pad left/right on a controller maps to the same per-item adjust.
    fn adjust(&mut self, ctx: &mut GameContext, direction: i64) {
        self.adjust_row(ctx, direction);
    }
}

impl_state_for_menu!(OnlineHubState);

/// Open the account page, or hand over the address if the browser fails.
fn open_account_page(ctx: &mut GameContext, url: &str) -> Option<&'static str> {
    let copied = ctx.write_clipboard_text(url);
    if open_url(url) {
        return Some(if copied {
            " The address is also on your clipboard."
        } else {
            ""
        });
    }
    if copied {
        ctx.say("The browser could not be opened. The address is on your clipboard.");
    } else {
        ctx.say(&format!(
            "The browser could not be opened and the clipboard did \
             not take the address. Go to {url} in any browser."
        ));
    }
    None
}

pub struct ConfirmAccountDeletionState {
    menu: MenuCore<Self>,
}

impl ConfirmAccountDeletionState {
    pub const TITLE: &'static str = "Delete account";

    fn new() -> Self {
        Self {
            menu: MenuCore::new(Self::TITLE),
        }
    }

    fn open_delete_page(&mut self, ctx: &mut GameContext) {
        ctx.pop_state();
        let url = format!("{}/account/delete", base_url());
        if let Some(clipboard_note) = open_account_page(ctx, &url) {
            ctx.say(&format!(
                "Opening the account deletion page in your browser.{clipboard_note}"
            ));
        }
    }
}

impl Menu for ConfirmAccountDeletionState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        let current = self.current_text(ctx);
        ctx.say(&format!(
            "Deleting your orinks.net account permanently removes its online data, including \
             your cloud backups. Careers saved on your device stay there. Confirm deletion in \
             your browser. {current}"
        ));
    }

    fn build_items(&mut self, _ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        vec![
            MenuItem::new("Cancel", |s: &mut Self, ctx| s.go_back(ctx)),
            MenuItem::new("Open account deletion page", |s: &mut Self, ctx| {
                s.open_delete_page(ctx);
            }),
        ]
    }
}

impl_state_for_menu!(ConfirmAccountDeletionState);
