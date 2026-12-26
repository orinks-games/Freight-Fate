//! A separate control follows each nearby vehicle. The highway bed is an
//! existing stereo recording and stays on its ordinary bus.

use hearken::audio::{Bus, HeadphoneSource, Insert};

use super::{HearkenBackend, CH_TRAFFIC_SOUNDS};
use crate::audio::CH_WILDLIFE;

#[cfg(test)]
mod tests;

const BUSES: [Bus; CH_TRAFFIC_SOUNDS.len()] =
    [Bus("vehicle_1"), Bus("vehicle_2"), Bus("vehicle_3")];

fn traffic_bus(channel: u32) -> Option<Bus> {
    if channel == CH_WILDLIFE {
        return Some(Bus("roadside_wildlife"));
    }
    CH_TRAFFIC_SOUNDS
        .iter()
        .position(|&slot| slot == channel)
        .map(|i| BUSES[i])
}

impl HearkenBackend {
    /// A fresh handle keeps the previous occupant's fading tail at its last
    /// position. A device reopen reuses the current occupant's bus insert.
    pub(super) fn new_traffic_bus(&mut self, channel: u32) -> Option<Bus> {
        let bus = traffic_bus(channel)?;
        self.audio
            .set_bus_insert(bus, Some(Insert::Headphones(HeadphoneSource::default())));
        Some(bus)
    }

    pub(super) fn position_traffic(&mut self, channel: u32, pan: f64, azimuth: Option<f64>) {
        let Some(entry) = self.loops.get(&channel) else {
            return;
        };
        let Some(Insert::Headphones(source)) =
            traffic_bus(channel).and_then(|bus| self.audio.bus_insert(bus))
        else {
            self.set_loop_pan(channel, pan);
            return;
        };
        let was_active = source.azimuth().is_some();
        if let Some(angle) = azimuth.filter(|a| a.is_finite()) {
            source.set_azimuth(angle as f32);
            if !was_active {
                // The filter now supplies both ears. Leaving the balance
                // panner off-center would attenuate the far ear twice.
                self.audio.set_pan_over(entry.sound, 0.0, 10);
            }
        } else {
            if was_active {
                source.bypass();
            }
            self.audio.set_pan_over(
                entry.sound,
                pan.clamp(-1.0, 1.0) as f32,
                if was_active { 10 } else { 0 },
            );
        }
    }
}
