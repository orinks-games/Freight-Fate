//! The rap station's row in Settings, Audio: its state, and Enter to add
//! or remove its optional pack. Removing while it downloads stops the
//! download. The rules are `ff_core::radio_rap::install`; the work is
//! `crate::radio_pack`.

use super::*;
use crate::radio_pack::{row_state, station_frequency, station_name};

impl SettingsCategoryState {
    /// The row: "<station>: installed", "not installed", "downloading,
    /// N percent" or "download failed".
    pub(super) fn rap_pack_row() -> Row {
        MenuItem::new(
            Label::dynamic(|_s, ctx: &GameContext| {
                format!(
                    "{}: {}",
                    station_name(),
                    row_state(&ctx.services.rap_pack.state())
                )
            }),
            |s: &mut SettingsCategoryState, ctx| s.toggle_rap_pack(ctx),
        )
        .help(Label::dynamic(|_s, ctx: &GameContext| {
            let megabytes = (ctx.services.rap_pack.pack_bytes() as f64 / 1e6)
                .round()
                .max(1.0);
            format!(
                "A radio station on {}, an optional {megabytes} megabyte download. Enter adds or removes it.",
                station_frequency()
            )
        }))
    }

    /// Enter on the row: add the pack when it is not there, remove it (or
    /// stop its download) when it is. The row then reads its new state.
    pub(super) fn toggle_rap_pack(&mut self, ctx: &mut GameContext) {
        use ff_core::radio_rap::install::Install;
        let service = ctx.services.rap_pack.clone();
        match service.state().install {
            Install::NotInstalled | Install::Failed(_) => service.add(),
            Install::Installed | Install::Downloading { .. } | Install::Checking => {
                service.remove()
            }
        }
        if let Some(choice) = service.take_choice_change() {
            ctx.settings.radio_rap_pack = choice.as_setting().to_string();
        }
        self.announce(ctx);
    }
}
