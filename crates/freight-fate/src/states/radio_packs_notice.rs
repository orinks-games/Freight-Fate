//! The message at start that says where the radio stations are.
//!
//! Every Freight Fate station is a download (`ff_core::radio_packs`). The
//! first time the game reaches the main menu while one of the stations cut
//! from `music.pak` is missing, this screen says once where to add them,
//! before the main menu, so its line is never queued behind the menu's
//! first row where the next key would cut it off (Orinks, 2026-11-30: a
//! message, no question). Enter or Escape goes on to the main menu, and the
//! message is never shown again, whatever the player does next. It
//! downloads nothing and changes no pack's choice; Download all is a row in
//! Settings, Audio, Radio stations.

use ff_core::radio_packs::install::Choice;
use ff_core::radio_packs::RadioPack;

use crate::app::GameContext;
use crate::impl_state_for_menu;
use crate::states::base::{Menu, MenuCore, MenuItem};
use crate::states::main_menu::MainMenuState;

pub struct RadioPacksNoticeState {
    menu: MenuCore<Self>,
}

impl Default for RadioPacksNoticeState {
    fn default() -> Self {
        Self {
            menu: MenuCore::new(Self::TITLE),
        }
    }
}

impl RadioPacksNoticeState {
    pub const TITLE: &'static str = "Radio stations";
    pub const MESSAGE: &'static str = "Freight Fate's radio stations are separate downloads. \
         Add them in Settings, Audio, Radio stations.";

    pub fn new() -> Self {
        Self::default()
    }

    /// Whether this launch shows the message: never shown before, and a
    /// station cut from `music.pak` is neither installed nor on its way.
    pub fn is_owed(ctx: &GameContext) -> bool {
        if ctx.settings.radio_packs_notice_seen {
            return false;
        }
        let packs = &ctx.services.radio_packs;
        RadioPack::ALL
            .into_iter()
            .filter(|pack| *pack != RadioPack::Rap)
            .any(|pack| !packs.installed(pack) && packs.state(pack).choice != Choice::Yes)
    }

    /// The main menu, by way of this message when it is owed.
    pub fn or_main_menu(ctx: &GameContext) -> crate::app::SharedState {
        if Self::is_owed(ctx) {
            crate::app::share(Self::new())
        } else {
            crate::app::share(MainMenuState::new())
        }
    }

    /// Spend the message and go on to the main menu, which announces
    /// itself.
    fn finish(&mut self, ctx: &mut GameContext) {
        ctx.settings.radio_packs_notice_seen = true;
        if let Err(e) = ctx.settings.save() {
            // The worst case is hearing it once more next launch.
            log::warn!("Could not save settings: {e}");
        }
        ctx.reset_to(MainMenuState::new());
    }
}

impl Menu for RadioPacksNoticeState {
    /// A message to dismiss: Escape dismisses it, so touch adds no Back row.
    fn touch_back_row(&self) -> bool {
        false
    }

    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        let text = format!("{} {}", Self::MESSAGE, self.current_text(ctx));
        ctx.say(&text);
    }

    fn build_items(&mut self, _ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        vec![MenuItem::new("OK", |s: &mut Self, ctx| s.finish(ctx))]
    }

    fn go_back(&mut self, ctx: &mut GameContext) {
        // Never stuck here, and never shown twice.
        self.finish(ctx);
    }

    fn lines(&self, ctx: &GameContext) -> Vec<String> {
        let core = self.menu();
        let mut out = vec![
            core.title.clone(),
            String::new(),
            Self::MESSAGE.to_string(),
            String::new(),
        ];
        for (i, item) in core.items.iter().enumerate() {
            let marker = if i == core.index { "> " } else { "  " };
            out.push(format!("{marker}{}", item.text(self, ctx)));
        }
        out
    }
}

impl_state_for_menu!(RadioPacksNoticeState);
