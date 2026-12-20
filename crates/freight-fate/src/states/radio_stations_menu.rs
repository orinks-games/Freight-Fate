//! Settings, Audio, Radio stations: one row per station pack the player
//! adds or removes, and Download all when there are two or more.
//!
//! A row reads "<pack>: <state>". Enter adds a pack that is not installed
//! (or whose download failed), and removes, cancels or unqueues it
//! otherwise; the row then reads its new state. Left and Right do nothing
//! and say nothing. Download all adds every pack that has nothing
//! installed, queued or downloading, one at a time, and with nothing left
//! to add its Enter does nothing and says nothing. The rules are
//! `ff_core::radio_packs::install`; the work is `crate::radio_pack`.

use ff_core::radio_packs::RadioPack;

use crate::app::GameContext;
use crate::impl_state_for_menu;
use crate::radio_pack::{download_all_value, row_help, row_state};
use crate::states::base::{Label, Menu, MenuCore, MenuItem};

pub const TITLE: &str = "Radio stations";
/// The Settings, Audio row's help.
pub const HELP: &str = "Add or remove Freight Fate's radio station downloads.";
const DOWNLOAD_ALL_HELP: &str = "Downloads every station pack you do not have, one at a time.";

pub struct RadioStationsMenuState {
    menu: MenuCore<Self>,
}

impl Default for RadioStationsMenuState {
    fn default() -> Self {
        Self::new()
    }
}

impl RadioStationsMenuState {
    pub fn new() -> Self {
        Self {
            menu: MenuCore::new(TITLE),
        }
    }

    /// The Download all row's value as the list stands.
    pub fn download_all_text(ctx: &GameContext) -> String {
        let service = &ctx.services.radio_packs;
        let rows: Vec<_> = service
            .download_packs()
            .into_iter()
            .map(|pack| (pack, service.state(pack), service.pack_bytes(pack)))
            .collect();
        download_all_value(&rows)
    }

    /// A pack row's text: "Country: not installed, 74 megabytes".
    pub fn row_text(ctx: &GameContext, pack: RadioPack) -> String {
        let service = &ctx.services.radio_packs;
        format!(
            "{}: {}",
            pack.spoken(),
            row_state(&service.state(pack), service.pack_bytes(pack))
        )
    }

    fn toggle(&mut self, ctx: &mut GameContext, pack: RadioPack) {
        let service = ctx.services.radio_packs.clone();
        if service.state(pack).addable() {
            service.add(pack);
        } else {
            service.remove(pack);
        }
        self.save(ctx);
        self.speak_current(ctx);
    }

    fn download_all(&mut self, ctx: &mut GameContext) {
        let service = ctx.services.radio_packs.clone();
        let packs = service.download_packs();
        if !packs.iter().any(|pack| service.state(*pack).addable()) {
            return;
        }
        service.add_all();
        self.save(ctx);
        self.speak_current(ctx);
    }

    fn save(&mut self, ctx: &mut GameContext) {
        if ctx.services.radio_packs.save_choices(&mut ctx.settings) {
            if let Err(e) = ctx.settings.save() {
                log::warn!("Could not save settings: {e}");
            }
        }
    }
}

impl Menu for RadioStationsMenuState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let packs = ctx.services.radio_packs.download_packs();
        let mut items = Vec::new();
        if packs.len() >= 2 {
            items.push(
                MenuItem::new(
                    Label::dynamic(|_s: &Self, ctx: &GameContext| {
                        format!("Download all: {}", Self::download_all_text(ctx))
                    }),
                    |s: &mut Self, ctx| s.download_all(ctx),
                )
                .help(DOWNLOAD_ALL_HELP),
            );
        }
        for pack in packs {
            let bytes = ctx.services.radio_packs.pack_bytes(pack);
            items.push(
                MenuItem::new(
                    Label::dynamic(move |_s: &Self, ctx: &GameContext| Self::row_text(ctx, pack)),
                    move |s: &mut Self, ctx| s.toggle(ctx, pack),
                )
                .help(row_help(pack, bytes)),
            );
        }
        items.push(MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx)));
        items
    }
}

impl_state_for_menu!(RadioStationsMenuState);
