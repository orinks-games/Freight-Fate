//! iPhone and iPad Game Center menu: sign-in status, dashboard, achievements,
//! leaderboards, and manual progress sync.

use hearken_game_center::{AuthState, DashboardPage};

use crate::app::GameContext;
use crate::impl_state_for_menu;
use crate::states::base::{Label, Menu, MenuCore, MenuItem};

const INTRO_HELP: &str = "Check your Game Center sign-in, open your Game Center achievements or \
leaderboards, or sync your earned progress now.";

pub struct GameCenterMenuState {
    menu: MenuCore<Self>,
}

impl Default for GameCenterMenuState {
    fn default() -> Self {
        Self::new()
    }
}

impl GameCenterMenuState {
    pub fn new() -> Self {
        Self {
            menu: MenuCore::new("Game Center").with_intro_help(INTRO_HELP),
        }
    }

    fn status_label(ctx: &GameContext) -> String {
        match ctx.services.game_center.auth_state() {
            AuthState::Authenticated(player) => {
                format!("Game Center: signed in as {}", player.display_name)
            }
            AuthState::Authenticating => "Game Center: signing in".to_string(),
            AuthState::Unauthenticated | AuthState::Failed(_) => {
                "Sign in to Game Center".to_string()
            }
            AuthState::Unavailable => "Game Center: unavailable".to_string(),
        }
    }

    fn activate_status(&mut self, ctx: &mut GameContext) {
        match ctx.services.game_center.auth_state().clone() {
            AuthState::Authenticated(player) => {
                ctx.say(&format!(
                    "Signed in to Game Center as {}.",
                    player.display_name
                ));
            }
            AuthState::Authenticating => {
                ctx.say("Signing in to Game Center.");
            }
            AuthState::Unauthenticated | AuthState::Failed(_) => {
                ctx.services.game_center.authenticate_from_menu();
                self.refresh(ctx, true);
                ctx.say("Signing in to Game Center.");
            }
            AuthState::Unavailable => {
                ctx.say("Game Center is only available on iPhone and iPad.");
            }
        }
    }

    fn open_dashboard(&mut self, ctx: &mut GameContext, page: DashboardPage) {
        if !ctx.services.game_center.is_available() {
            ctx.say("Game Center is only available on iPhone and iPad.");
            return;
        }
        if !ctx.services.game_center.is_authenticated() {
            ctx.say("Sign in to Game Center first.");
            return;
        }
        // Whole lines: an "Opening {label}." frame took other "Opening ..."
        // lines apart in translation.
        let line = match page {
            DashboardPage::Achievements => "Opening Game Center achievements.",
            DashboardPage::Leaderboards | DashboardPage::Leaderboard(_) => {
                "Opening Game Center leaderboards."
            }
            DashboardPage::Default | DashboardPage::LocalPlayerProfile => "Opening Game Center.",
        };
        ctx.services.game_center.show_dashboard(page);
        ctx.say(line);
    }

    fn sync_now(&mut self, ctx: &mut GameContext) {
        if !ctx.services.game_center.is_available() {
            ctx.say("Game Center is only available on iPhone and iPad.");
            return;
        }
        if !ctx.services.game_center.is_authenticated() {
            ctx.say("Sign in to Game Center first.");
            return;
        }
        let (achievements, scores) = ctx.force_sync_game_center();
        ctx.say(&format!(
            "Sent {achievements} achievements and {scores} leaderboards to Game Center."
        ));
    }
}

impl Menu for GameCenterMenuState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn update(&mut self, ctx: &mut GameContext, _dt: f64) {
        if let Some(notice) = ctx.services.game_center.take_menu_notice() {
            self.refresh(ctx, true);
            ctx.say(&notice);
        }
    }

    fn build_items(&mut self, _ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        vec![
            MenuItem::new(
                Label::dynamic(|_: &Self, ctx| Self::status_label(ctx)),
                |s: &mut Self, ctx| s.activate_status(ctx),
            )
            .help("Your Game Center account status. Activate to sign in."),
            MenuItem::new("Open Game Center", |s: &mut Self, ctx| {
                s.open_dashboard(ctx, DashboardPage::Default);
            })
            .help("Open the Apple Game Center dashboard."),
            MenuItem::new("Game Center achievements", |s: &mut Self, ctx| {
                s.open_dashboard(ctx, DashboardPage::Achievements);
            })
            .help("View your unlocked Freight Fate achievements in Game Center."),
            MenuItem::new("Game Center leaderboards", |s: &mut Self, ctx| {
                s.open_dashboard(ctx, DashboardPage::Leaderboards);
            })
            .help("Compare your miles, deliveries, earnings, level, and streaks."),
            MenuItem::new("Sync progress now", |s: &mut Self, ctx| {
                s.sync_now(ctx);
            })
            .help("Send your earned achievements and career stats to Game Center."),
            MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx))
                .help("Return to the main menu."),
        ]
    }
}

impl_state_for_menu!(GameCenterMenuState);
