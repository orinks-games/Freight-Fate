use super::*;

#[derive(Clone, Copy)]
pub(in crate::audio) struct WeatherOutgoing {
    pub sound: Sound,
    pub gain: f64,
}

#[derive(Clone, Copy)]
pub(in crate::audio) struct WeatherTransition {
    pub outgoing: Option<WeatherOutgoing>,
    pub elapsed: f64,
    pub duration: f64,
}

fn crossfade_gains(progress: f64) -> (f64, f64) {
    let angle = progress.clamp(0.0, 1.0) * std::f64::consts::FRAC_PI_2;
    (angle.cos(), angle.sin())
}

impl HearkenBackend {
    pub(super) fn is_weather_channel(channel: u32) -> bool {
        matches!(channel, CH_WEATHER | CH_WEATHER_B | CH_RAIN_GLASS)
    }

    pub(super) fn weather_fade_seconds(fade_ms: u32) -> f64 {
        (fade_ms.max(40) as f64 / 1_000.0).min(1.2)
    }

    pub(super) fn weather_effective_gain(&self, channel: u32) -> f64 {
        let Some(entry) = self.loops.get(&channel) else {
            return 0.0;
        };
        let Some(transition) = self.weather_transitions.get(&channel) else {
            return entry.gain;
        };
        let progress = (transition.elapsed / transition.duration.max(f64::EPSILON)).clamp(0.0, 1.0);
        entry.gain * crossfade_gains(progress).1
    }

    pub(super) fn stop_weather_outgoing(&mut self, channel: u32) {
        if let Some(transition) = self.weather_transitions.remove(&channel) {
            if let Some(outgoing) = transition.outgoing {
                self.audio.stop(outgoing.sound, 0);
            }
        }
    }

    pub(super) fn apply_weather_transition(&mut self, channel: u32) {
        let Some(transition) = self.weather_transitions.get(&channel).copied() else {
            return;
        };
        let progress = (transition.elapsed / transition.duration.max(f64::EPSILON)).clamp(0.0, 1.0);
        let (outgoing_gain, incoming_gain) = crossfade_gains(progress);
        if let Some(outgoing) = transition.outgoing {
            if self.audio.is_playing(outgoing.sound) {
                self.audio.set_volume_over(
                    outgoing.sound,
                    level(
                        &self.buses,
                        Category::Weather,
                        outgoing.gain * outgoing_gain,
                    ),
                    0,
                );
            }
        }
        if let Some(entry) = self.loops.get(&channel) {
            if self.audio.is_playing(entry.sound) {
                self.audio.set_volume_over(
                    entry.sound,
                    level(&self.buses, Category::Weather, entry.gain * incoming_gain),
                    0,
                );
            }
        }
    }

    pub(in crate::audio) fn advance_weather_transitions(&mut self, dt: f64) {
        for channel in [CH_WEATHER, CH_WEATHER_B, CH_RAIN_GLASS] {
            if !self.weather_transitions.contains_key(&channel) {
                continue;
            }
            if let Some(transition) = self.weather_transitions.get_mut(&channel) {
                transition.elapsed = (transition.elapsed + dt.max(0.0)).min(transition.duration);
            }
            self.apply_weather_transition(channel);
            let finished = self
                .weather_transitions
                .get(&channel)
                .is_some_and(|t| t.elapsed >= t.duration);
            if finished {
                if let Some(transition) = self.weather_transitions.remove(&channel) {
                    if let Some(outgoing) = transition.outgoing {
                        self.audio.stop(outgoing.sound, 0);
                    }
                }
                if self.loops.contains_key(&channel) {
                    self.apply_loop_volume(channel, 0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::crossfade_gains;

    #[test]
    fn weather_crossfade_has_no_midpoint_level_hole() {
        let (old_start, new_start) = crossfade_gains(0.0);
        let (old_mid, new_mid) = crossfade_gains(0.5);
        let (old_end, new_end) = crossfade_gains(1.0);
        assert!((old_start - 1.0).abs() < 1e-12 && new_start.abs() < 1e-12);
        assert!((old_mid * old_mid + new_mid * new_mid - 1.0).abs() < 1e-12);
        assert!(old_end.abs() < 1e-12 && (new_end - 1.0).abs() < 1e-12);
    }
}
