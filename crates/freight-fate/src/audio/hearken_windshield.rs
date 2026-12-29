//! A recorded stereo field spans two points. Keep each channel's original
//! timing and level envelope, including the return stroke.
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

use ff_core::wav::pcm16_wav;
use hearken::audio::{Bus, ClipSource, Sound, Start, Vec3};
use kira::sound::static_sound::StaticSoundData;

use super::{hearken_cab::DETAILS, hearken_clips::FfClips, HearkenBackend};

fn blade(key: &str) -> bool {
    matches!(
        key.strip_prefix("cab/wiper_swipe_")
            .or_else(|| key.strip_prefix("cab/wiper_squeak_")),
        Some("low_a" | "low_b" | "high_a" | "high_b")
    )
}

type Channels = [Arc<[u8]>; 2];

/// Only the eight named windshield recordings are cached, per audio pool.
#[derive(Default)]
pub(super) struct SpatialClips {
    pairs: HashMap<String, Channels>,
}

fn split(bytes: Arc<[u8]>) -> Option<Channels> {
    let clip = StaticSoundData::from_cursor(Cursor::new(bytes)).ok()?;
    if clip.frames.is_empty() || clip.frames.len() > 3 * clip.sample_rate as usize {
        return None;
    }
    Some([false, true].map(|right| {
        let samples: Vec<i16> = clip
            .frames
            .iter()
            .map(|frame| {
                let v = if right { frame.right } else { frame.left };
                (v.clamp(-1.0, 1.0) * 32767.0).round() as i16
            })
            .collect();
        Arc::from(pcm16_wav(&samples, 1, clip.sample_rate))
    }))
}

impl ClipSource for SpatialClips {
    fn load(&mut self, key: &str) -> Option<Arc<[u8]>> {
        let Some((side, name)) = key.split_once(':').filter(|(_, name)| blade(name)) else {
            return FfClips.load(key);
        };
        let index = match side {
            "left" => 0,
            "right" => 1,
            _ => return None,
        };
        if let Some(pair) = self.pairs.get(name) {
            return Some(pair[index].clone());
        }
        let pair = split(FfClips.load(name)?)?;
        let channel = pair[index].clone();
        self.pairs.insert(name.to_owned(), pair);
        Some(channel)
    }
}

impl HearkenBackend {
    /// Keep the direct stereo image. The quieter pair models sound coming
    /// back from two points on the glass without folding the sweep to mono.
    pub(super) fn play_with_positions(
        &mut self,
        key: &str,
        data: Arc<[u8]>,
        bus: Bus,
        start: Start,
    ) -> Sound {
        if let Some(field) = super::hearken_traffic::pass_field(key, start.pan, self.listening_mode)
        {
            if let Some((recording, _)) = FfClips::sfx(field) {
                // The recorded field already places both ears. Balancing
                // it a second time would nearly mute the far side.
                return self.audio.play_clip(field, recording, bus, start.pan(0.0));
            }
        }
        if self.cab_scene.is_none() || !blade(key) || start.looping {
            return self.audio.play_clip(key, data, bus, start);
        }
        let keys = [format!("left:{key}"), format!("right:{key}")];
        // Prepare both sides before choosing their shared sample time.
        if !self.audio.has_clip(&keys[0]) {
            return self.audio.play_clip(key, data, bus, start);
        }
        let start = start.at(self.audio.clock_s() + 0.020);
        let direct = self.audio.play_clip(key, data, bus, start);
        if direct == Sound::NONE {
            return direct;
        }
        let points = [Vec3::new(-0.49, 0.83, -0.08), Vec3::new(0.49, 0.83, -0.08)];
        let returns = start.volume(start.volume * 0.075);
        let pair = [0, 1].map(|i| {
            self.audio
                .start_at_with(&keys[i], Some(points[i]), DETAILS, returns)
        });
        if pair.contains(&Sound::NONE) {
            for side in pair {
                if side != Sound::NONE {
                    self.audio.stop(side, 0);
                }
            }
        }
        direct
    }
}
