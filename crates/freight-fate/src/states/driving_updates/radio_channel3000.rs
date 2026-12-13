//! Channel 3000 on 87.7: playing the schedule `ff_core::channel3000` runs.
//!
//! The station is always on the air. Its schedule advances on the same
//! airtime clock as every other station (`advance_radio_airtime`), whether
//! the radio is on it, on another station or off, and it reads the truck's
//! local hour as it goes, so the daypart a programme comes from is the one
//! outside the cab when the clip before it ended. Tuning in drops the
//! driver into whatever is on, part way through, like the other stations;
//! while tuned, each new clip plays as the schedule reaches it.
//!
//! The clips come from Channel 3000's station pack, a download in
//! Settings, Audio, Radio stations like the others: the station is on the
//! dial only while that pack is installed (`radio_packs::gate_station_packs`
//! and `sync_station_packs`), and the schedule runs whether it is or not,
//! so a pack added mid-drive joins a station already on the air. A clip
//! that will not read takes the station off the dial, and the radio lands
//! the way it does for any station that leaves, rather than sit on dead
//! air.
//!
//! Its own file because `radio` is already past the 1000-line limit.

use ff_core::channel3000::{clip_asset_key, default_manifest, Schedule, CHANNEL_3000_ID};
use ff_core::radio::{default_radio_catalog, RadioStation};

use crate::app::GameContext;
use crate::states::driving::DrivingState;

/// The schedule this drive's Channel 3000 runs, signed on `airtime_s`
/// before the drive began (the head start every station gets) at the
/// drive's starting local hour. The install state lets the schedule start
/// without opening the pack. `None` when this build has no manifest.
pub fn channel3000_for_drive(
    trip_seed: i64,
    local_hour: f64,
    airtime_s: f64,
    holiday_available: bool,
) -> Option<Schedule> {
    let mut schedule = Schedule::broadcast(&format!("{trip_seed}|{CHANNEL_3000_ID}"))?;
    schedule.set_holiday_available(holiday_available);
    schedule.advance(airtime_s, local_hour);
    Some(schedule)
}

/// Check the mounted pack when tuning or changing clips. Older downloads
/// contain the regular shows alone.
fn prepare_clip(schedule: &mut Schedule, hour: f64) {
    if let Some(clip) = default_manifest().and_then(|m| m.holiday_clips.first()) {
        schedule.set_holiday_available(super::radio_packs::clip_readable(&clip_asset_key(
            &clip.key,
        )));
    }
    schedule.advance(0.0, hour);
}

impl DrivingState {
    pub fn is_channel3000(station: &RadioStation) -> bool {
        station.id == CHANNEL_3000_ID
    }

    /// Put Channel 3000 on the dial, or take it off, whatever its pack's
    /// state: a test's stand-in for the pack where only the dial matters.
    /// Never on without a schedule to play.
    pub fn set_channel3000_on_dial(&mut self, on: bool) {
        let on = on && self.channel3000.is_some();
        let listed = self.radio.catalog.iter().any(Self::is_channel3000);
        if on && !listed {
            if let Some(row) = default_radio_catalog()
                .iter()
                .find(|s| Self::is_channel3000(s))
            {
                let mut catalog = self.radio.catalog.clone();
                catalog.push(row.clone());
                self.radio.set_catalog(catalog);
            }
        } else if !on && listed {
            let catalog = self
                .radio
                .catalog
                .iter()
                .filter(|s| !Self::is_channel3000(s))
                .cloned()
                .collect();
            self.radio.set_catalog(catalog);
        }
    }

    /// Channel 3000's share of the airtime clock: `dt` real seconds at the
    /// truck's local hour now.
    pub fn advance_channel3000(&mut self, dt: f64) {
        let hour = self.trip.local_hour();
        if let Some(schedule) = self.channel3000.as_mut() {
            schedule.advance(dt, hour);
        }
    }

    /// Tune in: the clip on the air, from as far into it as the station has
    /// got. Every clip on this station is a programme or a short piece of
    /// its own glue, and a real dial lands mid-sentence on a TV channel as
    /// on anything else, so unlike a music station's spoken breaks nothing
    /// here is held back to play from the top.
    pub fn start_channel3000(&mut self, ctx: &mut GameContext, fade_ms: u32) {
        self.radio_station_id = CHANNEL_3000_ID.to_string();
        self.radio_playlist = Vec::new();
        self.radio_playing_key.clear();
        self.radio_break_queue = Vec::new();
        let hour = self.trip.local_hour();
        let Some(schedule) = self.channel3000.as_mut() else {
            return;
        };
        prepare_clip(schedule, hour);
        let Some(clip) = schedule.on_air() else {
            return;
        };
        self.channel3000_serial = schedule.serial();
        let key = clip_asset_key(&clip.key);
        let elapsed_s = schedule.elapsed_s();
        // Unreadable, the station is off the dial and the next frame's
        // playback tunes wherever the dial landed.
        self.play_channel3000_clip(ctx, key, fade_ms, elapsed_s);
    }

    /// Play one of the station's clips. False, and nothing played, when it
    /// will not read from the pack: the station then leaves the dial, the
    /// way a music station whose clips will not read does.
    fn play_channel3000_clip(
        &mut self,
        ctx: &mut GameContext,
        key: String,
        fade_ms: u32,
        elapsed_s: f64,
    ) -> bool {
        if !super::radio_packs::clip_readable(&key) {
            self.radio_station_id = CHANNEL_3000_ID.to_string();
            self.take_station_off_dial();
            return false;
        }
        self.radio_playing_key = key;
        ctx.audio
            .play_music_at(&self.radio_playing_key, fade_ms, elapsed_s);
        true
    }

    /// While tuned: start each new clip as the schedule reaches it. The
    /// schedule itself has already advanced this frame.
    pub fn update_channel3000_playback(&mut self, ctx: &mut GameContext) {
        if self.radio_station_id != CHANNEL_3000_ID {
            self.start_channel3000(ctx, 2500);
            return;
        }
        let hour = self.trip.local_hour();
        let Some(schedule) = self.channel3000.as_mut() else {
            return;
        };
        if schedule.serial() == self.channel3000_serial {
            return;
        }
        prepare_clip(schedule, hour);
        let Some(clip) = schedule.on_air() else {
            return;
        };
        self.channel3000_serial = schedule.serial();
        let key = clip_asset_key(&clip.key);
        let elapsed_s = schedule.elapsed_s();
        if !self.play_channel3000_clip(ctx, key, 300, elapsed_s)
            && self.radio.enabled
            && self.trip.truck.engine_on
        {
            self.play_radio_current(ctx);
        }
    }

    /// Shift+Y on Channel 3000: the title of what is on, from the schedule.
    /// `None` when `station` is not Channel 3000.
    pub fn channel3000_now_playing(&mut self, station: &RadioStation) -> Option<String> {
        if !Self::is_channel3000(station) {
            return None;
        }
        let hour = self.trip.local_hour();
        let schedule = self.channel3000.as_mut()?;
        schedule.start(hour);
        let title = schedule.on_air()?.title.trim();
        let name = station.display_name();
        // The station's own glue is titled with the station's name: saying
        // it twice in one line tells the driver nothing more.
        if title.is_empty() || title == name {
            return Some(format!("Now playing on {name}."));
        }
        // "Weigh In!" and "Are You Afraid of the Data?" end their own
        // sentences; the rest get a full stop.
        let stop = if title.ends_with(['.', '!', '?']) {
            ""
        } else {
            "."
        };
        Some(format!("Now playing on {name}: {title}{stop}"))
    }
}
