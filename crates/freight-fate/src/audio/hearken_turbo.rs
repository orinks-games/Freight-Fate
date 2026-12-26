//! Optional recorded turbo voices belong to the bank that actually started.

use std::sync::Arc;

use ff_core::models::trucks::turbo_level_for_model;
use ff_core::sim::turbo::{TURBO_BLOWOFF_KEY, TURBO_FADE_MS, TURBO_SPOOL_KEY};
use hearken::audio::{Audio, Bus, Sound, Start};

use super::assets::asset_bytes;
use super::diesel::Bank;
use super::hearken_backend::HearkenBackend;
use super::CH_TURBO;

#[cfg(test)]
#[path = "hearken_turbo_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "hearken_turbo_audit.rs"]
mod audit;

#[derive(Default)]
pub(super) struct BankTurbo {
    boost: Option<Arc<[u8]>>,
    unload: Option<Arc<[u8]>>,
}

impl BankTurbo {
    fn load(bank: Bank) -> Self {
        let load = |name| {
            let key = format!("{}/{name}", bank.family());
            asset_bytes(&key, &["ogg"]).map(|(bytes, _)| bytes)
        };
        Self {
            boost: load("boost"),
            unload: load("unload"),
        }
    }

    pub(super) fn play(
        &mut self,
        audio: &mut Audio,
        key: &str,
        bus: Bus,
        start: Start,
    ) -> Option<Sound> {
        let clip = match key {
            TURBO_SPOOL_KEY => &mut self.boost,
            TURBO_BLOWOFF_KEY => &mut self.unload,
            _ => return None,
        };
        let bytes = Arc::clone(clip.as_ref()?);
        if let Ok(sound) = audio.try_play_clip(key, bytes, bus, start) {
            return Some(sound);
        }
        // Retry the ordinary recording for this cue, and keep using it
        // until the next ignition rather than decoding a bad clip again.
        *clip = None;
        None
    }
}

impl HearkenBackend {
    pub(super) fn prepare_bank_turbo(&mut self, bank: Bank) {
        if self
            .selected_truck
            .as_deref()
            .is_some_and(|truck| turbo_level_for_model(truck) > 0.0)
        {
            self.bank_turbo = BankTurbo::load(bank);
            if self.bank_turbo.boost.is_some() {
                // A stock spool may still be fading from a different voice.
                self.stop_loop(CH_TURBO, TURBO_FADE_MS);
            }
        }
    }

    pub(super) fn clear_bank_turbo(&mut self) {
        if self.bank_turbo.boost.is_some() {
            self.stop_loop(CH_TURBO, TURBO_FADE_MS);
        }
        self.bank_turbo = BankTurbo::default();
    }
}
