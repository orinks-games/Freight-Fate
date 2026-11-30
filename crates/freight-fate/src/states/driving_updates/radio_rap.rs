//! The Sticky 89.9: the dial gate and the clips that will not read.
//!
//! Its songs come from an optional pack in the player's data folder. A
//! drive that starts without the pack installed leaves the station off the
//! dial, the Radio app and favorites playback, as a build without Channel
//! 3000's pack does. While tuned, a song whose clip is not in the pack is
//! passed over for the next one that is, and if none will read (the pack
//! was removed mid-drive) the station leaves the dial and the radio falls
//! back the way any station that leaves does. It never sits on dead air.

use ff_core::assets_pack::RAP_PACK_SLOT;
use ff_core::radio::RadioStation;
use ff_core::radio_rap::{CLIP_KEY_PREFIX, RAP_STATION_ID};
use ff_core::radio_rotation::RotationCue;

use crate::states::driving::DrivingState;

/// Whether a rotation key's clip reads: anything outside `rap/` is someone
/// else's business, and a `rap/` key needs its entry in the mounted pack.
pub fn rap_clip_readable(key: &str) -> bool {
    !key.starts_with(CLIP_KEY_PREFIX) || RAP_PACK_SLOT.has(&format!("{key}.opus"))
}

/// Take the rap station out of `catalog` when its pack is not installed.
pub fn gate_rap_station(catalog: &mut Vec<RadioStation>, installed: bool) {
    if !installed {
        catalog.retain(|station| station.id != RAP_STATION_ID);
    }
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

/// Whether the tuned station must leave the dial: only The Sticky, and only
/// when no clip of its pool reads. Any other station, even one with an empty
/// pool, stays where it is and leaves The Sticky alone.
pub(crate) fn leaves_the_dial(
    station_id: &str,
    playlist: &[String],
    readable: &dyn Fn(&str) -> bool,
) -> bool {
    station_id == RAP_STATION_ID && first_readable(playlist, 0, readable).is_none()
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
    pub fn is_rap_station(station: &RadioStation) -> bool {
        station.id == RAP_STATION_ID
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

    /// Take the rap station off the dial for the rest of this drive.
    pub fn take_rap_station_off_dial(&mut self) {
        if !self.radio.catalog.iter().any(Self::is_rap_station) {
            return;
        }
        log::warn!("No rap station clip reads; the station leaves the dial");
        let catalog = self
            .radio
            .catalog
            .iter()
            .filter(|s| !Self::is_rap_station(s))
            .cloned()
            .collect();
        self.radio.set_catalog(catalog);
        self.radio_station_id.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn only_the_sticky_leaves_the_dial_and_only_when_nothing_reads() {
        assert!(!leaves_the_dial("route_playlist", &[], &only(&[])));
        assert!(!leaves_the_dial("route_playlist", &playlist(), &only(&[])));
        assert!(leaves_the_dial(RAP_STATION_ID, &playlist(), &only(&[])));
        assert!(leaves_the_dial(RAP_STATION_ID, &[], &only(&[])));
        assert!(!leaves_the_dial(
            RAP_STATION_ID,
            &playlist(),
            &only(&["rap/c"])
        ));
    }

    #[test]
    fn keys_outside_the_rap_folder_always_read() {
        assert!(rap_clip_readable("music/roadhouse_01"));
        assert!(rap_clip_readable("c3k/anything"));
    }

    #[test]
    fn the_station_leaves_the_catalog_without_its_pack() {
        let rap = ff_core::radio::default_radio_catalog()
            .iter()
            .find(|s| s.id == RAP_STATION_ID)
            .expect("the catalog carries the rap station");
        let mut catalog = vec![rap.clone()];
        gate_rap_station(&mut catalog, true);
        assert_eq!(catalog.len(), 1);
        gate_rap_station(&mut catalog, false);
        assert!(catalog.is_empty());
    }
}
