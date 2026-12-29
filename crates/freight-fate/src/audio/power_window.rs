//! The window mechanism follows the cab, independent of the engine voice.

use std::sync::Arc;

use super::assets::asset_bytes;
use super::hearken_clips::{pcm16_samples, CAB_SAMPLE_RATE};
use super::WINDOW_TRAVEL_TAIL;

const KEYS: [&str; 6] = [
    "cab/window_lower_switch",
    "cab/window_lower",
    "cab/window_bottom",
    "cab/window_raise_switch",
    "cab/window_raise",
    "cab/window_seal",
];

fn uses_power_window(truck: &str) -> bool {
    // The hand-me-down and explicitly classic/stripped conventional cabs
    // keep the older mechanism, as does the basic yard tractor.
    ff_core::models::trucks::truck_model(truck).is_some()
        && !matches!(
            truck,
            "hand_me_down_sleeper" | "old_longnose" | "plain_jane_conventional" | "yard_mule"
        )
}

pub(super) struct PowerWindow([Arc<[u8]>; KEYS.len()]);

impl PowerWindow {
    pub(super) fn load(truck: &str) -> Option<Self> {
        if !uses_power_window(truck) {
            return None;
        }
        Self::load_with(|key| {
            let name = key.strip_prefix("cab/window_")?;
            asset_bytes(&format!("controls/power_window/{name}"), &["wav"]).map(|(bytes, _)| bytes)
        })
    }

    pub(super) fn load_with(mut read: impl FnMut(&str) -> Option<Arc<[u8]>>) -> Option<Self> {
        let mut clips = Vec::with_capacity(KEYS.len());
        let tail = WINDOW_TRAVEL_TAIL
            .resolve(Some(f64::from(CAB_SAMPLE_RATE)))
            .ok()?;
        for key in KEYS {
            let bytes = read(key)?;
            let frame_count = [1, 2].into_iter().find_map(|channels| {
                let samples = pcm16_samples(&bytes, channels)?;
                Some(samples.len() / (usize::from(channels) * 2))
            })?;
            if matches!(key, "cab/window_raise" | "cab/window_lower")
                && frame_count as f64 / f64::from(CAB_SAMPLE_RATE) < tail.end_s
            {
                return None;
            }
            clips.push(bytes);
        }
        // Keep the whole mechanism consistent when an older or partial pack
        // has no complete electric mechanism.
        Some(Self(clips.try_into().ok()?))
    }

    pub(super) fn clip(&self, key: &str) -> Option<&Arc<[u8]>> {
        let index = KEYS.iter().position(|&candidate| candidate == key)?;
        Some(&self.0[index])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mechanism_follows_truck_character_and_requires_all_six_cuts() {
        for older in [
            "old_longnose",
            "hand_me_down_sleeper",
            "plain_jane_conventional",
            "yard_mule",
            "unknown",
        ] {
            assert!(!uses_power_window(older), "{older}");
        }
        for modern in [
            "interstate_condo",
            "cabover_revival",
            "centurion_longhood",
            "trainer_day_cab",
        ] {
            assert!(uses_power_window(modern), "{modern}");
        }
        let long: Arc<[u8]> = ff_core::wav::pcm16_wav(&vec![0; 110_400], 1, CAB_SAMPLE_RATE).into();
        let short: Arc<[u8]> = ff_core::wav::pcm16_wav(&[0; 48], 1, CAB_SAMPLE_RATE).into();
        assert!(
            PowerWindow::load_with(|key| (key != "cab/window_seal").then(|| Arc::clone(&long)))
                .is_none()
        );
        assert!(PowerWindow::load_with(|_| Some(Arc::clone(&short))).is_none());
        assert!(PowerWindow::load_with(|_| Some(Arc::clone(&long))).is_some());
    }
}
