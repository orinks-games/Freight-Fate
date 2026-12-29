//! A separate control follows each nearby vehicle. The highway bed is an
//! existing stereo recording and stays on its ordinary bus.

use ff_core::settings::ListeningMode;
use hearken::audio::{Bus, HeadphoneSource, Insert};

use super::{HearkenBackend, CH_TRAFFIC_SOUNDS};
use crate::audio::CH_WILDLIFE;

#[cfg(test)]
mod tests;

/// The two scripted passes have fixed lanes and timing. These alternate
/// edits carry the whole path, including the change from front to rear.
/// Use the ordinary source for mono, a different side, or an older pack.
/// Live traffic keeps following its simulated position on the buses below.
pub(super) fn pass_field(key: &str, pan: f32, mode: ListeningMode) -> Option<&'static str> {
    use ListeningMode::{Headphones, Speakers};
    match (key, mode) {
        ("traffic/trooper_pass", Headphones) if pan < 0.0 => {
            Some("traffic/field/patrol_headphones")
        }
        ("traffic/trooper_pass", Speakers) if pan < 0.0 => Some("traffic/field/patrol_speakers"),
        ("traffic/car_pass", Headphones) if pan > 0.0 => Some("traffic/field/overtake_headphones"),
        ("traffic/car_pass", Speakers) if pan > 0.0 => Some("traffic/field/overtake_speakers"),
        _ => None,
    }
}

pub(super) const BUSES: [Bus; CH_TRAFFIC_SOUNDS.len()] =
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
        let Some(entry) = self.loops.get_mut(&channel) else {
            return;
        };
        entry.pan = pan;
        entry.azimuth = azimuth.filter(|angle| angle.is_finite());
        self.apply_loop_position(channel, 0);
    }

    pub(super) fn apply_loop_position(&mut self, channel: u32, ramp_ms: u32) {
        let Some(entry) = self.loops.get(&channel) else {
            return;
        };
        let pan = self.output_pan(entry.pan);
        let sound = entry.sound;
        let Some(Insert::Headphones(source)) =
            traffic_bus(channel).and_then(|bus| self.audio.bus_insert(bus))
        else {
            self.audio.set_pan_over(sound, pan, ramp_ms);
            return;
        };

        let was_active = source.azimuth().is_some();
        if let Some(angle) = entry
            .azimuth
            .filter(|_| self.listening_mode == ListeningMode::Headphones)
        {
            source.set_azimuth(angle as f32);
            if !was_active {
                // The HRTF supplies both ears. Center the balance panner
                // so it doesn't attenuate the far ear a second time.
                self.audio.set_pan_over(sound, 0.0, ramp_ms.max(10));
            }
        } else {
            if was_active {
                source.bypass();
            }
            self.audio.set_pan_over(
                sound,
                pan,
                if was_active { ramp_ms.max(10) } else { ramp_ms },
            );
        }
    }
}
