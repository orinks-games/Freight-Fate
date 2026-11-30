//! The rap station's one question, asked inside the update.
//!
//! "Download and restart" on the update prompt opens this screen while the
//! player has never answered about the rap station's pack. Yes or No is
//! saved and the update goes on; the question is never asked again (see
//! `ff_core::radio_rap::install`). The download itself runs after the
//! restart, in the build that pins the pack. Escape goes back without an
//! answer and without the update.

use crate::app::GameContext;
use crate::impl_state_for_menu;
use crate::radio_pack::{station_frequency, station_name};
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

    /// What the screen asks: the station, where it is, and its size.
    pub fn question(ctx: &GameContext) -> String {
        let format = ff_core::radio::default_radio_catalog()
            .iter()
            .find(|s| s.id == ff_core::radio_rap::RAP_STATION_ID)
            .map(|s| s.format.clone())
            .unwrap_or_default();
        let megabytes = (ctx.services.rap_pack.pack_bytes() as f64 / 1e6)
            .round()
            .max(1.0);
        format!(
            "Add {name}? {format} on {frequency}, a {megabytes} megabyte download.",
            name = station_name(),
            format = capitalized(&format),
            frequency = station_frequency(),
        )
    }

    fn answer(&mut self, ctx: &mut GameContext, yes: bool) {
        ctx.services.rap_pack.offer_answered(yes);
        if let Some(choice) = ctx.services.rap_pack.take_choice_change() {
            ctx.settings.radio_rap_pack = choice.as_setting().to_string();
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

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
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
                .help("Leaves it out. You can add it later in Settings, Audio."),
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
