//! The Sticky's one question, asked inside the update.
//!
//! "Download and restart" on the update prompt opens this screen while the
//! player has never answered about the rap station's pack. Yes or No is
//! saved and the update goes on; the question is never asked again (see
//! `ff_core::radio_rap::install`). The download itself runs after the
//! restart, in the build that pins the pack. Escape goes back without an
//! answer and without the update.

use crate::app::GameContext;
use crate::impl_state_for_menu;
use crate::radio_pack::{station_format, station_name};
use crate::states::base::{Menu, MenuCore, MenuItem};
use crate::states::update::UpdateDownloadState;
use crate::updater::UpdateInfo;

pub struct RapPackOfferState {
    menu: MenuCore<Self>,
    info: UpdateInfo,
    mirror: Option<String>,
    /// The download screen the answer opens; built from `info` and
    /// `mirror` when no test put one here.
    download: Option<UpdateDownloadState>,
}

impl RapPackOfferState {
    pub fn new(info: UpdateInfo, mirror: Option<String>) -> Self {
        Self {
            menu: MenuCore::new(&station_name()),
            info,
            mirror,
            download: None,
        }
    }

    /// Open `download` after the answer instead of a real download (test seam).
    pub fn with_download(mut self, download: UpdateDownloadState) -> Self {
        self.download = Some(download);
        self
    }

    /// What the screen asks: the station, its music, and its size.
    pub fn question(ctx: &GameContext) -> String {
        let megabytes = crate::radio_pack::megabytes_of(
            ctx.services
                .radio_packs
                .pack_bytes(ff_core::radio_packs::RadioPack::Rap),
        );
        format!(
            "Add {}? {}, a {megabytes} megabyte download.",
            station_name(),
            station_format(),
        )
    }

    fn answer(&mut self, ctx: &mut GameContext, yes: bool) {
        ctx.services.radio_packs.offer_answered(yes);
        if ctx.services.radio_packs.save_choices(&mut ctx.settings) {
            if let Err(e) = ctx.settings.save() {
                log::warn!("Could not save settings: {e}");
            }
        }
        let download = self.download.take().unwrap_or_else(|| {
            UpdateDownloadState::new_with_mirror(self.info.clone(), self.mirror.clone())
        });
        ctx.replace_state(download);
    }
}

impl Menu for RapPackOfferState {
    /// A question to answer: Escape backs out, so touch adds no Back row.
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
        let text = format!("{} {}", Self::question(ctx), self.current_text(ctx));
        ctx.say(&text);
    }

    fn build_items(&mut self, _ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        vec![
            MenuItem::new("Yes", |s: &mut Self, ctx| s.answer(ctx, true))
                .help("Downloads the station after the update restarts the game."),
            MenuItem::new("No", |s: &mut Self, ctx| s.answer(ctx, false))
                .help("Leaves it out. You can add it later in Settings, Audio, Radio stations."),
        ]
    }

    fn lines(&self, ctx: &GameContext) -> Vec<String> {
        let core = self.menu();
        let mut out = vec![
            core.title.clone(),
            String::new(),
            Self::question(ctx),
            String::new(),
        ];
        for (i, item) in core.items.iter().enumerate() {
            let marker = if i == core.index { "> " } else { "  " };
            out.push(format!("{marker}{}", item.text(self, ctx)));
        }
        out
    }
}

impl_state_for_menu!(RapPackOfferState);
