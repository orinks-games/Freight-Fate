//! Station packs on the dial: the gate, and the clips that will not read.
//!
//! A station whose songs come from a downloaded pack (The Sticky's
//! `radio-rap.pak`, and the format packs as they become downloads) is on
//! the dial only while its pack is installed, the way a build without
//! Channel 3000's pack leaves that station out; the Radio app and
//! favorites playback follow the dial. The Roadhouse is the exception:
//! without its pack it stays where Synthesized music or streamer-safe mode
//! wants it and plays synthesized music, and its Night Line leaves with
//! the pack. A pack added or removed mid-drive puts its stations on or
//! takes them off at once. While tuned, a song whose clip is not in the
//! pack is passed over for the next one that is, and if none will read the
//! station leaves the dial and the radio falls back the way any station
//! that leaves does. It never sits on dead air.

use ff_core::radio::{RadioStation, SAFE_ROUTE_PLAYLIST};
use ff_core::radio_packs::{pack_for_key, pack_for_station, stations_of, RadioPack};
use ff_core::radio_rotation::RotationCue;

use crate::app::GameContext;
use crate::states::driving::DrivingState;

/// Whether a rotation key's clip reads: a clip kept in the game or in
/// `music.pak` always does, and one from a downloaded pack needs its entry
/// in that pack.
pub fn clip_readable(key: &str) -> bool {
    match pack_for_key(key) {
        Some(pack) if pack.is_download() => {
            let slot = pack.slot();
            slot.has_key(slot.prefix(), key)
        }
        _ => true,
    }
}

/// The downloaded pack a station's songs come from, or `None` for a
/// station that plays from the game itself. The Roadhouse never counts: it
/// has synthesized music to fall back on.
pub fn download_pack_of(station: &RadioStation) -> Option<RadioPack> {
    if station.id == SAFE_ROUTE_PLAYLIST {
        return None;
    }
    pack_for_station(station).filter(|pack| pack.is_download())
}

/// Take out of `catalog` every station whose pack is not installed. The
/// Roadhouse's row stays: whether it is on the dial is `RadioState`'s call.
pub fn gate_station_packs(catalog: &mut Vec<RadioStation>, installed: &dyn Fn(RadioPack) -> bool) {
    catalog.retain(|station| {
        station.id == SAFE_ROUTE_PLAYLIST || pack_for_station(station).is_none_or(installed)
    });
}

/// Every pack's installed flag, in [`RadioPack::ALL`] order.
pub fn installed_packs(ctx: &GameContext) -> [bool; RadioPack::ALL.len()] {
    RadioPack::ALL.map(|pack| ctx.services.radio_packs.installed(pack))
}

/// The first playlist index from `index` on (wrapping) whose clip reads, or
/// `None` when none does.
pub(crate) fn first_readable(
    playlist: &[String],
    index: usize,
    readable: &dyn Fn(&str) -> bool,
) -> Option<usize> {
    let len = playlist.len();
    (0..len)
        .map(|step| (index + step) % len)
        .find(|&i| readable(&playlist[i]))
}

/// Whether the tuned station must leave the dial: only a station whose
/// pack is a download, and only when no clip of its pool reads. Any other
/// station, even one with an empty pool, stays where it is.
pub(crate) fn leaves_the_dial(
    station: &RadioStation,
    playlist: &[String],
    readable: &dyn Fn(&str) -> bool,
) -> bool {
    download_pack_of(station).is_some() && first_readable(playlist, 0, readable).is_none()
}

/// Fit a cue to what reads: a break item that will not read ends the break,
/// and a song that will not read gives way to the next one that does, from
/// its top. `false` when nothing on the station reads.
pub(crate) fn fit_cue(
    cue: &mut RotationCue,
    playlist: &[String],
    readable: &dyn Fn(&str) -> bool,
) -> bool {
    if cue.in_break() && !readable(&cue.current_key(playlist)) {
        cue.break_queue.clear();
        cue.break_pos = 0;
        cue.elapsed_s = 0.0;
    }
    if cue.in_break() {
        return true;
    }
    match first_readable(playlist, cue.track_index, readable) {
        Some(i) if i == cue.track_index => true,
        Some(i) => {
            cue.track_index = i;
            cue.elapsed_s = 0.0;
            true
        }
        None => false,
    }
}

impl DrivingState {
    /// Whether the Roadhouse is on the dial: always with its pack, and
    /// without it only where it plays synthesized music.
    pub fn roadhouse_on_dial(&self) -> bool {
        self.radio
            .station_by_id(SAFE_ROUTE_PLAYLIST)
            .is_some_and(|station| self.radio.roadhouse_on_dial(station))
    }

    /// [`first_readable`] over this station's playlist.
    pub(crate) fn first_readable_track(
        &self,
        index: usize,
        readable: &dyn Fn(&str) -> bool,
    ) -> Option<usize> {
        first_readable(&self.radio_playlist, index, readable)
    }

    /// [`fit_cue`] over this station's playlist.
    pub(crate) fn fit_cue_to_readable(
        &self,
        cue: &mut RotationCue,
        readable: &dyn Fn(&str) -> bool,
    ) -> bool {
        fit_cue(cue, &self.radio_playlist, readable)
    }

    /// Take the tuned station off the dial for the rest of this drive: none
    /// of its pack's clips read.
    pub fn take_station_off_dial(&mut self) {
        let id = std::mem::take(&mut self.radio_station_id);
        if !self.radio.catalog.iter().any(|s| s.id == id) {
            return;
        }
        log::warn!("No clip of {id} reads; the station leaves the dial");
        let catalog = self
            .radio
            .catalog
            .iter()
            .filter(|s| s.id != id)
            .cloned()
            .collect();
        self.radio.set_catalog(catalog);
    }

    /// Follow the station packs as they come and go mid-drive: a pack that
    /// finishes downloading puts its stations on the dial, one removed
    /// takes them off, and the Roadhouse turns synthesized without its
    /// pack. The cab retunes only when the station it was playing left.
    pub fn sync_station_packs(&mut self, ctx: &mut GameContext) {
        let now = installed_packs(ctx);
        if now == self.station_packs_seen {
            return;
        }
        let before = std::mem::replace(&mut self.station_packs_seen, now);
        let tuned = self.radio.current_station().id;
        self.radio.roadhouse_absent = !now[RadioPack::Roadhouse.index()];
        let mut catalog = self.radio.catalog.clone();
        gate_station_packs(&mut catalog, &|pack| now[pack.index()]);
        for pack in RadioPack::ALL {
            if now[pack.index()] && !before[pack.index()] {
                for station in stations_of(pack) {
                    if station.id != SAFE_ROUTE_PLAYLIST
                        && !catalog.iter().any(|s| s.id == station.id)
                    {
                        catalog.push(station.clone());
                    }
                }
            }
        }
        log::info!(
            "Station packs changed mid-drive: {}",
            ctx.services.radio_packs.status()
        );
        self.radio.set_catalog(catalog);
        self.restart_roadhouse_on_synth_change(ctx);
        if self.radio.current_station().id != tuned
            && self.radio.enabled
            && self.trip.truck.engine_on
        {
            self.play_radio_current(ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ff_core::radio_rap::RAP_STATION_ID;

    fn playlist() -> Vec<String> {
        ["rap/a", "rap/b", "rap/c", "rap/d"]
            .map(String::from)
            .to_vec()
    }

    fn only(keys: &'static [&'static str]) -> impl Fn(&str) -> bool {
        move |key| keys.contains(&key)
    }

    #[test]
    fn the_next_readable_song_wraps_past_the_end() {
        let list = playlist();
        assert_eq!(first_readable(&list, 1, &only(&["rap/b"])), Some(1));
        assert_eq!(first_readable(&list, 2, &only(&["rap/a"])), Some(0));
        assert_eq!(
            first_readable(&list, 3, &only(&["rap/b", "rap/d"])),
            Some(3)
        );
        assert_eq!(first_readable(&list, 0, &only(&[])), None);
        assert_eq!(first_readable(&[], 0, &only(&["rap/a"])), None);
    }

    #[test]
    fn a_song_that_will_not_read_gives_way_from_the_top() {
        let list = playlist();
        let mut cue = RotationCue {
            track_index: 3,
            elapsed_s: 40.0,
            ..RotationCue::default()
        };
        assert!(fit_cue(&mut cue, &list, &only(&["rap/b"])));
        assert_eq!(cue.track_index, 1);
        assert_eq!(cue.elapsed_s, 0.0);
    }

    #[test]
    fn a_readable_song_keeps_its_place() {
        let list = playlist();
        let mut cue = RotationCue {
            track_index: 2,
            elapsed_s: 40.0,
            ..RotationCue::default()
        };
        assert!(fit_cue(&mut cue, &list, &only(&["rap/c"])));
        assert_eq!((cue.track_index, cue.elapsed_s), (2, 40.0));
    }

    #[test]
    fn a_break_item_that_will_not_read_ends_the_break() {
        let list = playlist();
        let mut cue = RotationCue {
            track_index: 0,
            break_queue: vec!["rap/id_sticky_01".into()],
            elapsed_s: 2.0,
            ..RotationCue::default()
        };
        assert!(fit_cue(&mut cue, &list, &only(&["rap/a"])));
        assert!(!cue.in_break());
        assert_eq!((cue.track_index, cue.elapsed_s), (0, 0.0));
    }

    #[test]
    fn nothing_readable_says_so() {
        let mut cue = RotationCue::default();
        assert!(!fit_cue(&mut cue, &playlist(), &only(&[])));
    }

    fn station(id: &str) -> RadioStation {
        ff_core::radio::default_radio_catalog()
            .iter()
            .find(|s| s.id == id)
            .cloned()
            .unwrap_or_else(|| panic!("the catalog carries {id}"))
    }

    #[test]
    fn only_a_download_station_leaves_the_dial_and_only_when_nothing_reads() {
        let roadhouse = station(SAFE_ROUTE_PLAYLIST);
        let sticky = station(RAP_STATION_ID);
        assert!(!leaves_the_dial(&roadhouse, &[], &only(&[])));
        assert!(!leaves_the_dial(&roadhouse, &playlist(), &only(&[])));
        assert!(leaves_the_dial(&sticky, &playlist(), &only(&[])));
        assert!(leaves_the_dial(&sticky, &[], &only(&[])));
        assert!(!leaves_the_dial(&sticky, &playlist(), &only(&["rap/c"])));
    }

    #[test]
    fn clips_kept_in_the_game_always_read() {
        assert!(clip_readable("ad_bearclaw_diesel"));
        assert!(clip_readable("c3k/anything"));
        assert!(clip_readable("synth/day_01"));
    }

    #[test]
    fn a_station_leaves_the_catalog_without_its_pack_but_the_roadhouse_row_stays() {
        let catalog_of = |installed: &dyn Fn(RadioPack) -> bool| {
            let mut catalog = ff_core::radio::default_radio_catalog().to_vec();
            gate_station_packs(&mut catalog, installed);
            catalog.into_iter().map(|s| s.id).collect::<Vec<_>>()
        };
        let all = catalog_of(&|_| true);
        assert!(all.iter().any(|id| id == RAP_STATION_ID));
        let no_rap = catalog_of(&|pack| pack != RadioPack::Rap);
        assert!(!no_rap.iter().any(|id| id == RAP_STATION_ID));
        assert_eq!(no_rap.len() + stations_of(RadioPack::Rap).len(), all.len());
        let nothing = catalog_of(&|_| false);
        assert!(nothing.iter().any(|id| id == SAFE_ROUTE_PLAYLIST));
        for pack in RadioPack::ALL {
            for gone in stations_of(pack) {
                if gone.id != SAFE_ROUTE_PLAYLIST {
                    assert!(!nothing.contains(&gone.id), "{} stayed", gone.id);
                }
            }
        }
    }
}
