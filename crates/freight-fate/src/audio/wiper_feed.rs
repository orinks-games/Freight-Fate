//! The live wipers as a feed the audio thread pulls from.
//!
//! The game thread writes each frame's [`WiperDrive`] into a small seqlock of
//! atomics; the audio thread owns the [`WiperSynth`] and, on each pull, takes
//! the newest complete drive and renders. Nothing here blocks or allocates on
//! the audio thread: the game thread never touches the synth's lock, so the
//! audio thread's `try_lock` always gets it (and if it somehow did not, the
//! pull returns no frames, which the mixer plays as silence).

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;

use ff_core::wiper_synth::{WiperDrive, WiperSynth};

use super::{Feed, FeedRead};

/// The rate the wipers are computed at; the mixer resamples to the device.
pub const WIPER_SAMPLE_RATE: u32 = 48_000;

const RUNNING: u32 = 1;
const STALLED: u32 = 2;
const CONTINUES: u32 = 4;

/// The last published drive, written by one thread and read by another
/// without a lock: `seq` is odd while a write is under way.
#[derive(Default)]
struct DriveCell {
    seq: AtomicU32,
    phase: AtomicU64,
    rate: AtomicU64,
    dryness: AtomicU64,
    flags: AtomicU32,
    relays: AtomicU32,
    fresh_relays: AtomicU32,
}

impl DriveCell {
    /// One writer only: the game thread.
    fn write(&self, d: &WiperDrive) {
        let seq = self.seq.load(Ordering::Relaxed);
        self.seq.store(seq.wrapping_add(1), Ordering::Relaxed);
        std::sync::atomic::fence(Ordering::Release);
        self.phase.store(d.phase.to_bits(), Ordering::Relaxed);
        self.rate.store(d.rate.to_bits(), Ordering::Relaxed);
        self.dryness.store(d.dryness.to_bits(), Ordering::Relaxed);
        let flags = (if d.running { RUNNING } else { 0 })
            | (if d.stalled { STALLED } else { 0 })
            | (if d.continues { CONTINUES } else { 0 });
        self.flags.store(flags, Ordering::Relaxed);
        self.relays.store(d.relays, Ordering::Relaxed);
        self.fresh_relays.store(d.fresh_relays, Ordering::Relaxed);
        self.seq.store(seq.wrapping_add(2), Ordering::Release);
    }

    /// The drive and its sequence number, or `None` mid-write.
    fn read(&self) -> Option<(u32, WiperDrive)> {
        let before = self.seq.load(Ordering::Acquire);
        if before % 2 == 1 {
            return None;
        }
        let flags = self.flags.load(Ordering::Relaxed);
        let drive = WiperDrive {
            phase: f64::from_bits(self.phase.load(Ordering::Relaxed)),
            rate: f64::from_bits(self.rate.load(Ordering::Relaxed)),
            dryness: f64::from_bits(self.dryness.load(Ordering::Relaxed)),
            running: flags & RUNNING != 0,
            stalled: flags & STALLED != 0,
            continues: flags & CONTINUES != 0,
            relays: self.relays.load(Ordering::Relaxed),
            fresh_relays: self.fresh_relays.load(Ordering::Relaxed),
        };
        std::sync::atomic::fence(Ordering::Acquire);
        (self.seq.load(Ordering::Relaxed) == before).then_some((before, drive))
    }
}

/// The audio thread's side: the synth and the last drive it took.
struct Player {
    synth: WiperSynth,
    seen: Option<u32>,
}

/// The wipers' feed: hand it to the mixer, then [`publish`](Self::publish)
/// a drive every frame.
pub struct WiperFeed {
    drive: DriveCell,
    player: Mutex<Player>,
}

impl WiperFeed {
    pub fn new(seed: u64) -> Self {
        Self {
            drive: DriveCell::default(),
            player: Mutex::new(Player {
                synth: WiperSynth::new(WIPER_SAMPLE_RATE, seed),
                seen: None,
            }),
        }
    }

    /// Publish this frame's drive (game thread).
    pub fn publish(&self, drive: &WiperDrive) {
        self.drive.write(drive);
    }
}

impl Feed for WiperFeed {
    fn read(&self, out: &mut [[f32; 2]]) -> FeedRead {
        let Ok(mut player) = self.player.try_lock() else {
            return FeedRead {
                frames: 0,
                sample_rate: WIPER_SAMPLE_RATE,
            };
        };
        if let Some((seq, drive)) = self.drive.read() {
            if player.seen != Some(seq) {
                player.seen = Some(seq);
                player.synth.set(drive);
            }
        }
        player.synth.render(out);
        FeedRead {
            frames: out.len(),
            sample_rate: WIPER_SAMPLE_RATE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running() -> WiperDrive {
        WiperDrive {
            phase: 0.2,
            rate: 1.0 / 1.4,
            dryness: 0.0,
            running: true,
            stalled: false,
            continues: true,
            relays: 0,
            fresh_relays: 0,
        }
    }

    #[test]
    fn a_published_drive_round_trips() {
        let cell = DriveCell::default();
        let d = WiperDrive {
            stalled: true,
            relays: 7,
            fresh_relays: 1,
            ..running()
        };
        cell.write(&d);
        let (seq, got) = cell.read().unwrap();
        assert_eq!(got, d);
        assert_eq!(seq, 2);
    }

    #[test]
    fn the_feed_plays_a_running_drive_and_is_silent_before_one() {
        let feed = WiperFeed::new(1);
        let mut buf = vec![[0.0f32; 2]; 1_024];
        let read = feed.read(&mut buf);
        assert_eq!(read.frames, 1_024);
        assert_eq!(read.sample_rate, WIPER_SAMPLE_RATE);
        assert!(buf.iter().all(|f| *f == [0.0, 0.0]));
        let mut loud = 0.0f32;
        for _ in 0..20 {
            feed.publish(&running());
            feed.read(&mut buf);
            loud = buf
                .iter()
                .fold(loud, |m, [l, r]| m.max(l.abs()).max(r.abs()));
        }
        assert!(loud > 0.0);
    }
}
