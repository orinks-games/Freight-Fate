//! Settings, Audio's Radio stations row: Enter opens the list of station
//! packs (`crate::states::radio_stations_menu`).

use super::*;
use crate::states::radio_stations_menu::{RadioStationsMenuState, HELP, TITLE};

impl SettingsCategoryState {
    pub(super) fn radio_stations_row() -> Row {
        MenuItem::new(TITLE, |_s: &mut SettingsCategoryState, ctx| {
            ctx.push_state(RadioStationsMenuState::new())
        })
        .help(HELP)
    }
}
