//! Game Center menu visibility, sign-in flow, achievement reporting, and
//! leaderboard sync.

use crate::states_main_menu_support as menus;
use ff_core::models::profile::Profile;
use freight_fate::app::testing::TestApp;
use freight_fate::device;
use freight_fate::game_center::{GameCenterService, LB_DELIVERIES, LB_TOTAL_MILES};
use freight_fate::states::base::Key;
use freight_fate::states::game_center::GameCenterMenuState;
use freight_fate::states::main_menu::MainMenuState;
use hearken_game_center::{DashboardPage, FakeBackend, GameCenterEvent, PlayerInfo};

struct PhoneGuard(bool);

impl PhoneGuard {
    fn set(on: bool) -> Self {
        let prev = device::phone();
        device::force_phone(on);
        Self(prev)
    }
}

impl Drop for PhoneGuard {
    fn drop(&mut self) {
        device::force_phone(self.0);
    }
}

fn sample_player() -> PlayerInfo {
    PlayerInfo {
        game_player_id: "G:99".into(),
        team_player_id: "T:99".into(),
        display_name: "Highway Ace".into(),
        alias: "Highway Ace".into(),
        is_underage: false,
    }
}

#[test]
fn main_menu_hides_game_center_on_desktop_and_shows_on_ios() {
    {
        let _desktop = PhoneGuard::set(false);
        let mut app = TestApp::new();
        app.push_state(MainMenuState::new());
        let labels = menus::labels::<MainMenuState>(&app);
        assert!(
            !labels.iter().any(|l| l == "Game Center"),
            "desktop main menu should hide Game Center: {labels:?}"
        );
    }

    {
        let _iphone = PhoneGuard::set(true);
        let mut app = TestApp::new();
        app.push_state(MainMenuState::new());
        let labels = menus::labels::<MainMenuState>(&app);
        assert!(
            labels.iter().any(|l| l == "Game Center"),
            "iOS main menu should show Game Center: {labels:?}"
        );
        menus::move_to::<MainMenuState>(&mut app, "Game Center");
        menus::key(&mut app, Key::Return);
        assert!(menus::is::<GameCenterMenuState>(&app));
    }
}

#[test]
fn game_center_menu_signs_in_opens_dashboards_and_syncs_progress() {
    let _iphone = PhoneGuard::set(true);
    let fake = FakeBackend::new();
    let state = fake.state();
    let mut app = TestApp::new();
    app.ctx.services.game_center = GameCenterService::with_backend(Box::new(fake.clone()));

    let mut profile = Profile::new();
    profile.career.total_miles = 2500.0;
    profile.career.deliveries = 12;
    profile.career.total_earnings = 18_000.0;
    profile.career.on_time_streak = 5;
    app.ctx.profile = Some(profile);
    app.ctx.save_profile();

    app.push_state(GameCenterMenuState::new());
    menus::move_to::<GameCenterMenuState>(&mut app, "Sign in to Game Center");
    menus::key(&mut app, Key::Return);
    assert_eq!(state.lock().unwrap().auth_calls, 1);

    // Sign-in completes -> app.tick polls Game Center, backfills progress, and updates the menu.
    fake.push_event(GameCenterEvent::Authenticated(sample_player()));
    app.tick(0.05);

    let labels = menus::labels::<GameCenterMenuState>(&app);
    assert!(
        labels.iter().any(|l| l.contains("Highway Ace")),
        "expected signed-in player name in menu labels: {labels:?}"
    );

    // Live achievement unlock sends to Game Center.
    app.ctx.award_achievement("first_delivery");
    {
        let guard = state.lock().unwrap();
        assert!(
            guard
                .reported_achievements
                .iter()
                .any(|a| a.id == "net.orinks.freightfate.ach.first_delivery" && a.show_banner),
            "expected first_delivery live unlock: {:?}",
            guard.reported_achievements
        );
        assert!(
            guard
                .submitted_scores
                .iter()
                .any(|s| s.leaderboard_id == LB_TOTAL_MILES && s.score == 2500),
            "expected total miles score: {:?}",
            guard.submitted_scores
        );
        assert!(
            guard
                .submitted_scores
                .iter()
                .any(|s| s.leaderboard_id == LB_DELIVERIES && s.score == 12),
            "expected deliveries score: {:?}",
            guard.submitted_scores
        );
    }

    // Open achievements dashboard from menu.
    menus::move_to::<GameCenterMenuState>(&mut app, "Game Center achievements");
    menus::key(&mut app, Key::Return);
    assert_eq!(
        state.lock().unwrap().shown_dashboards,
        vec![DashboardPage::Achievements]
    );

    // Manual sync from menu.
    menus::move_to::<GameCenterMenuState>(&mut app, "Sync progress now");
    menus::key(&mut app, Key::Return);
    assert!(app.main_lines().iter().any(|line| line.contains("Synced")));
}
