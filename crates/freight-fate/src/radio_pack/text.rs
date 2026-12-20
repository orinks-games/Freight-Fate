//! What the station packs say: the spoken results, and the Settings rows'
//! values. The wording is fixed by Brief 1 (2026-11-30).

use ff_core::radio_packs::install::{Install, Line, PackState};
use ff_core::radio_packs::{megabytes, RadioPack};

use super::Spoken;

/// The rap station's name, from the catalog row.
pub fn station_name() -> String {
    ff_core::radio::default_radio_catalog()
        .iter()
        .find(|s| s.id == ff_core::radio_rap::RAP_STATION_ID)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| "The rap station".to_string())
}

/// The rap station's format from the catalog row, capitalized: "Hip-hop,
/// rap and R&B".
pub fn station_format() -> String {
    let format = ff_core::radio::default_radio_catalog()
        .iter()
        .find(|s| s.id == ff_core::radio_rap::RAP_STATION_ID)
        .map(|s| s.format.clone())
        .unwrap_or_default();
    let mut chars = format.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// A pinned size as the player hears it.
pub fn megabytes_of(bytes: u64) -> u64 {
    megabytes(bytes)
}

const TRY_AGAIN: &str = "Try again from Settings, Audio, Radio stations.";

/// What a spoken result says.
pub fn line_text(spoken: Spoken) -> String {
    let name = spoken.pack.spoken();
    match spoken.line {
        Line::Installed => format!("{name} downloaded."),
        Line::Failed => format!("{name} could not download. {TRY_AGAIN}"),
        Line::BatchDone { failed: 0 } => "Radio stations downloaded.".to_string(),
        Line::BatchDone { failed: 1 } => {
            format!("1 station pack could not download. {TRY_AGAIN}")
        }
        Line::BatchDone { failed } => {
            format!("{failed} station packs could not download. {TRY_AGAIN}")
        }
    }
}

/// A pack row's value: "not installed, 74 megabytes", "waiting",
/// "downloading, 30 percent", "updating, 30 percent", "checking",
/// "installed" or "download failed".
pub fn row_state(state: &PackState, bytes: u64) -> String {
    match state.install {
        Install::NotInstalled => format!("not installed, {} megabytes", megabytes(bytes)),
        Install::Queued { .. } => "waiting".to_string(),
        Install::Downloading { .. } => {
            format!("downloading, {} percent", state.percent().unwrap_or(0))
        }
        Install::Updating { .. } => {
            format!("updating, {} percent", state.percent().unwrap_or(0))
        }
        Install::Checking => "checking".to_string(),
        Install::Installed | Install::InstalledStale => "installed".to_string(),
        Install::Failed(_) => "download failed".to_string(),
    }
}

/// The Download all row's value over `rows` (each pack, its state and its
/// pinned size): "10 packs, 405 megabytes", "1 pack, 62 megabytes",
/// "downloading" while the last ones are on their way, or "all installed".
pub fn download_all_value(rows: &[(RadioPack, PackState, u64)]) -> String {
    let addable: Vec<u64> = rows
        .iter()
        .filter(|(_, state, _)| state.addable())
        .map(|(_, _, bytes)| *bytes)
        .collect();
    if addable.is_empty() {
        let busy = rows
            .iter()
            .any(|(_, state, _)| state.queued() || state.downloading());
        return if busy { "downloading" } else { "all installed" }.to_string();
    }
    let total = megabytes(addable.iter().sum());
    match addable.len() {
        1 => format!("1 pack, {total} megabytes"),
        n => format!("{n} packs, {total} megabytes"),
    }
}

/// A pack row's help: the stations it holds, from the catalog. The
/// Sticky's keeps the help its row had before the list, which says more.
/// Channel 3000's one station has the pack's own name, so a station list
/// would only repeat the label: its help says what is on it.
pub fn row_help(pack: RadioPack, bytes: u64) -> String {
    match pack {
        RadioPack::Rap => format!(
            "{} radio, an optional {} megabyte download. Enter adds or removes it.",
            station_format(),
            megabytes(bytes)
        ),
        RadioPack::Channel3000 => CHANNEL_3000_HELP.to_string(),
        _ => ff_core::radio_packs::station_list(pack),
    }
}

/// Channel 3000's row help.
pub const CHANNEL_3000_HELP: &str =
    "A television channel on 87.7, with shows, sketches and commercials.";
