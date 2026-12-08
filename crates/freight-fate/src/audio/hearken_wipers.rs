//! The live wipers on the Hearken backend: one [`WiperFeed`] on the effects
//! bus while the arm moves.
//!
//! The feed starts on the first frame the arm leaves park and stops a
//! moment after it parks again ([`WIPER_STOP_AFTER_S`]); stopping is an
//! explicit call here, never a `Drop`. A feed that will not start logs one
//! warning and the wipers stay silent for the run.

use std::sync::Arc;

use ff_core::wiper_synth::{WiperDrive, WIPER_FEED_VOLUME};
use hearken::audio::{Bus, Sound};

use super::backend::Category;
use super::hearken_backend::{level, HearkenBackend};
use super::wiper_feed::WiperFeed;

/// Seconds the arm rests parked (or waiting between intermittent sweeps)
/// before its feed stops. Longer than the longest intermittent pause, so an
/// intermittent run keeps one feed.
pub const WIPER_STOP_AFTER_S: f64 = 4.0;

/// The feed's fade at the end, which the synth has already made silent.
const WIPER_STOP_FADE_MS: u32 = 50;

/// The wipers' feed on the mixer.
pub(super) struct WiperPlayback {
    feed: Arc<WiperFeed>,
    sound: Sound,
    /// Seconds since the arm last moved or stalled.
    rested_s: f64,
    resting: bool,
}

impl HearkenBackend {
    /// Take this frame's drive: start the feed when the arm moves, pass the
    /// drive on while it plays.
    pub(super) fn set_wiper_drive(&mut self, drive: &WiperDrive) {
        let active = drive.running || drive.stalled;
        if let Some(playback) = self.wipers.as_mut() {
            playback.feed.publish(drive);
            playback.resting = !active;
            if active {
                playback.rested_s = 0.0;
            }
            return;
        }
        if !drive.running || self.wiper_feed_failed {
            return;
        }
        // A fixed seed per start: the synth's randomness is its own, and a
        // drive that starts the wipers twice hears two different strokes
        // because the arm's place and timing differ.
        self.wiper_starts = self.wiper_starts.wrapping_add(1);
        let feed = Arc::new(WiperFeed::new(0x77_1be5 ^ u64::from(self.wiper_starts)));
        feed.publish(drive);
        let volume = level(&self.buses, Category::Sfx, WIPER_FEED_VOLUME);
        let sound = self
            .audio
            .start_feed_at_volume(feed.clone(), None, Bus::EFFECTS, volume);
        if sound == Sound::NONE {
            log::warn!("Could not start the windshield wiper sound; the wipers stay silent");
            self.wiper_feed_failed = true;
            return;
        }
        self.wipers = Some(WiperPlayback {
            feed,
            sound,
            rested_s: 0.0,
            resting: false,
        });
    }

    /// Count the arm's rest, and stop the feed once it has rested long
    /// enough.
    pub(super) fn update_wipers(&mut self, dt: f64) {
        let Some(playback) = self.wipers.as_mut() else {
            return;
        };
        if playback.resting {
            playback.rested_s += dt.max(0.0);
        }
        if playback.rested_s >= WIPER_STOP_AFTER_S || !self.audio.is_playing(playback.sound) {
            self.stop_wipers();
        }
    }

    /// Stop the wipers' feed now (the drive is over or paused).
    pub(super) fn stop_wipers(&mut self) {
        if let Some(playback) = self.wipers.take() {
            self.audio.stop(playback.sound, WIPER_STOP_FADE_MS);
        }
    }

    /// Follow a volume change.
    pub(super) fn relevel_wipers(&mut self) {
        if let Some(playback) = &self.wipers {
            let volume = level(&self.buses, Category::Sfx, WIPER_FEED_VOLUME);
            self.audio.set_volume_over(playback.sound, volume, 0);
        }
    }

    /// The wipers' sound on the mixer, for tests and diagnostics.
    pub fn wiper_sound(&self) -> Option<Sound> {
        self.wipers.as_ref().map(|p| p.sound)
    }
}
