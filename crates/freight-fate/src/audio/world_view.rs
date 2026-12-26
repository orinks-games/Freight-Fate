//! The listener's exposure to outdoor sound, independently of cab controls.

use ff_core::sim::cab::OUTSIDE_LIFT_OPEN;

use super::AudioView;

const VIEW_BLEND_S: f64 = 0.25;

#[derive(Clone, Copy)]
pub(crate) struct WorldAudioMix {
    cab: f64,
    turbo: f64,
    road_weather: f64,
}

impl AudioView {
    pub(crate) fn world_mix(self) -> WorldAudioMix {
        match self {
            Self::Driver => WorldAudioMix {
                cab: 1.0,
                turbo: 0.0,
                road_weather: 0.0,
            },
            Self::Hood => WorldAudioMix {
                cab: 0.0,
                turbo: 0.65,
                road_weather: 0.35,
            },
            Self::Chase => WorldAudioMix {
                cab: 0.0,
                turbo: 0.45,
                road_weather: 0.65,
            },
        }
    }
}

impl WorldAudioMix {
    pub(crate) fn turbo_exposure(self, glass: f64) -> f64 {
        self.cab * glass + self.turbo
    }

    pub(crate) fn road_weather_lift(self, glass: f64) -> f64 {
        1.0 + OUTSIDE_LIFT_OPEN * (self.cab * glass + self.road_weather)
    }

    pub(crate) fn nature_exposure(self, glass: f64) -> f64 {
        self.cab * glass + (1.0 - self.cab)
    }

    pub(crate) fn nature_pan(self) -> f64 {
        // The open bed leans toward the driver's window only in the cab.
        -0.5 * self.cab
    }
}

pub(crate) struct WorldAudioBlend {
    from: WorldAudioMix,
    target: AudioView,
    elapsed: f64,
}

impl Default for WorldAudioBlend {
    fn default() -> Self {
        Self {
            from: AudioView::Driver.world_mix(),
            target: AudioView::Driver,
            elapsed: VIEW_BLEND_S,
        }
    }
}

impl WorldAudioBlend {
    pub(crate) fn advance(&mut self, target: AudioView, dt: f64) {
        if self.target != target {
            // A rapid repeat changes direction from the current mix.
            self.from = self.mix();
            self.target = target;
            self.elapsed = 0.0;
        }
        self.elapsed = (self.elapsed + dt.max(0.0)).min(VIEW_BLEND_S);
    }

    pub(crate) fn mix(&self) -> WorldAudioMix {
        let target = self.target.world_mix();
        if self.elapsed >= VIEW_BLEND_S {
            return target;
        }
        let t = self.elapsed / VIEW_BLEND_S;
        let blend = t * t * (3.0 - 2.0 * t);
        let fade = |start, end| start + (end - start) * blend;
        WorldAudioMix {
            cab: fade(self.from.cab, target.cab),
            turbo: fade(self.from.turbo, target.turbo),
            road_weather: fade(self.from.road_weather, target.road_weather),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retargeting_starts_from_the_current_mix_and_settles_in_a_quarter_second() {
        let mut blend = WorldAudioBlend::default();
        blend.advance(AudioView::Hood, 0.1);
        let midway = blend.mix().turbo_exposure(0.0);
        assert!((0.0..0.65).contains(&midway));
        blend.advance(AudioView::Chase, 0.0);
        assert_eq!(blend.mix().turbo_exposure(0.0), midway);
        blend.advance(AudioView::Chase, 0.25);
        assert_eq!(blend.mix().turbo_exposure(0.0), 0.45);
        assert_eq!(blend.mix().turbo_exposure(1.0), 0.45);
        assert_eq!(
            blend.mix().road_weather_lift(0.0),
            blend.mix().road_weather_lift(1.0)
        );
        assert_eq!(blend.mix().nature_exposure(0.0), 1.0);
        assert_eq!(blend.mix().nature_exposure(1.0), 1.0);
        blend.advance(AudioView::Driver, 0.25);
        assert_eq!(blend.mix().turbo_exposure(0.32), 0.32);
        assert_eq!(blend.mix().road_weather_lift(0.32), 1.0 + 0.7 * 0.32);
        assert_eq!(blend.mix().nature_exposure(0.32), 0.32);
        assert_eq!(blend.mix().nature_pan(), -0.5);
    }
}
