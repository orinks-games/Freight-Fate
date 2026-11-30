//! The rap station on 93.5: the dial gate and the clips that will not read.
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

impl DrivingState {
    pub fn is_rap_station(station: &RadioStation) -> bool {
        station.id == RAP_STATION_ID
    }

    /// The first playlist index from `index` on whose clip reads, or `None`
    /// when none does.
    pub(crate) fn first_readable_track(
        &self,
        index: usize,
        readable: &dyn Fn(&str) -> bool,
    ) -> Option<usize> {
        let len = self.radio_playlist.len();
        (0..len)
            .map(|step| index + step)
            .find(|i| readable(&self.radio_playlist[i % len]))
    }

    /// Fit a cue to what reads: a break item that will not read ends the
    /// break, and a song that will not read gives way to the next one that
    /// does, from its top. `false` when nothing on the station reads.
    pub(crate) fn fit_cue_to_readable(
        &self,
        cue: &mut RotationCue,
        readable: &dyn Fn(&str) -> bool,
    ) -> bool {
        if cue.in_break() && !readable(&cue.current_key(&self.radio_playlist)) {
            cue.break_queue.clear();
            cue.break_pos = 0;
            cue.elapsed_s = 0.0;
        }
        if cue.in_break() {
            return true;
        }
        match self.first_readable_track(cue.track_index, readable) {
            Some(i) if i == cue.track_index => true,
            Some(i) => {
                cue.track_index = i;
                cue.elapsed_s = 0.0;
                true
            }
            None => false,
        }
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
