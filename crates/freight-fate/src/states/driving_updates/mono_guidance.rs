//! A single cadence for the centered directional taps used in Mono.

use ff_core::settings::ListeningMode;
use ff_core::sim::lane_change_assist::BlindSpotSide;

use crate::app::GameContext;
use crate::audio::{MONO_LEFT_KEY, MONO_RIGHT_KEY};
use crate::states::driving::DrivingState;
use crate::states::driving_core::assist_cues::BLIND_SPOT_CHIRP_KEY;

const LOCATOR_KEY: &str = "vehicle/lane_locator";
const PAN_DEAD_ZONE: f64 = 0.10;
const STEADY_CORRECTION_S: f64 = 0.08;
// The clips are 300 ms. Leave a gap so one double tap and the next
// direction cannot be mistaken for a single pattern.
const PATTERN_SPACING_S: f64 = 0.36;
const REPEAT_S: f64 = 0.78;
const ALERT_MAX_AGE_S: f64 = 0.45;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

impl Side {
    fn from_pan(pan: f64) -> Option<Self> {
        if !pan.is_finite() || pan.abs() < PAN_DEAD_ZONE {
            None
        } else if pan < 0.0 {
            Some(Self::Left)
        } else {
            Some(Self::Right)
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Left => MONO_LEFT_KEY,
            Self::Right => MONO_RIGHT_KEY,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cue {
    BlindSpot(Side),
    Edge(Side),
    Correction(Side),
    Locator(Option<Side>),
}

impl Cue {
    fn key(self) -> &'static str {
        match self {
            Self::BlindSpot(side)
            | Self::Edge(side)
            | Self::Correction(side)
            | Self::Locator(Some(side)) => side.key(),
            Self::Locator(None) => LOCATOR_KEY,
        }
    }

    fn gain(self, lane_loudness: f64) -> f64 {
        let gain = match self {
            Self::BlindSpot(_) => return 0.85,
            Self::Edge(_) => 0.67,
            Self::Correction(_) => 0.58,
            Self::Locator(_) => 0.5,
        };
        (gain * lane_loudness).min(1.0)
    }
}

#[derive(Debug, Default)]
enum Cadence {
    #[default]
    Ready,
    SinceLast {
        cue: Cue,
        seconds: f64,
    },
}

#[derive(Debug, Default)]
pub(crate) struct MonoGuidance {
    cadence: Cadence,
    alert: Option<(Cue, f64)>,
    edge: Option<Side>,
    locator: Option<Cue>,
    correction: Option<Side>,
    steady: Option<(Side, f64)>,
}

impl MonoGuidance {
    pub(crate) fn correction(&mut self, pan: f64) {
        self.correction = Side::from_pan(pan);
    }

    pub(crate) fn edge(&mut self, pan: f64) {
        self.edge = Side::from_pan(pan);
    }

    pub(crate) fn locator(&mut self, pan: f64) {
        self.locator = Some(Cue::Locator(Side::from_pan(pan)));
    }

    fn blind_spot(&mut self, side: BlindSpotSide) {
        let side = match side {
            BlindSpotSide::Left => Side::Left,
            BlindSpotSide::Right => Side::Right,
        };
        self.alert = Some((Cue::BlindSpot(side), ALERT_MAX_AGE_S));
    }

    fn off_road(&mut self, pan: f64) {
        // The blind-spot event wins if both happened in this frame.
        if !matches!(self.alert, Some((Cue::BlindSpot(_), _))) {
            self.alert = Side::from_pan(pan).map(|side| (Cue::Edge(side), ALERT_MAX_AGE_S));
        }
    }

    fn clear(&mut self) -> Option<&'static str> {
        let last = match self.cadence {
            Cadence::SinceLast { cue, .. } => Some(cue.key()),
            Cadence::Ready => None,
        };
        *self = Self::default();
        last
    }

    fn tick(&mut self, dt: f64) -> Option<Cue> {
        let dt = dt.min(REPEAT_S);
        if let Cadence::SinceLast { seconds, .. } = &mut self.cadence {
            *seconds = (*seconds + dt).min(REPEAT_S);
        }
        self.steady = self.correction.take().map(|side| {
            let elapsed = match self.steady {
                Some((before, elapsed)) if before == side => elapsed,
                _ => 0.0,
            };
            (side, (elapsed + dt).min(STEADY_CORRECTION_S))
        });
        let edge = self.edge.take().map(Cue::Edge);
        let correction = self
            .steady
            .filter(|&(_, age)| age >= STEADY_CORRECTION_S)
            .map(|(side, _)| Cue::Correction(side));
        // An active but still settling correction also owns the guide.
        // Do not sound the opposite-side locator while that guide wakes up.
        let locator = self.locator.take().filter(|_| self.steady.is_none());
        let alert = self.alert.map(|(cue, _)| cue);
        let next = alert.or(edge).or(correction).or(locator);
        let allowed = next.filter(|&next| match self.cadence {
            Cadence::Ready => true,
            Cadence::SinceLast { cue, seconds } => {
                seconds >= PATTERN_SPACING_S && (next != cue || seconds >= REPEAT_S)
            }
        });
        if let Some(cue) = allowed {
            self.cadence = Cadence::SinceLast { cue, seconds: 0.0 };
            if alert == Some(cue) {
                self.alert = None;
            }
        } else if let Some((cue, lifetime)) = self.alert {
            self.alert = (lifetime > dt).then_some((cue, lifetime - dt));
        }
        allowed
    }
}

impl DrivingState {
    pub(crate) fn play_blind_spot(&mut self, ctx: &mut GameContext, side: BlindSpotSide) {
        // The existing chirp identifies the hazard immediately. The shared
        // cadence supplies its side without playing over another pattern.
        ctx.audio.play_with(BLIND_SPOT_CHIRP_KEY, 0.85, side.pan());
        if ctx.settings.listening_mode() == ListeningMode::Mono {
            self.mono_guidance.blind_spot(side);
        }
    }

    pub(crate) fn mono_off_road(&mut self, ctx: &GameContext, pan: f64) {
        if ctx.settings.listening_mode() == ListeningMode::Mono {
            self.mono_guidance.off_road(pan);
        }
    }

    pub(crate) fn update_mono_guidance(&mut self, ctx: &mut GameContext, dt: f64) {
        if ctx.settings.listening_mode() != ListeningMode::Mono
            || ctx.co_driver_fast_forward
            || ctx.audio.master_volume() <= 0.0
            || ctx.audio.sfx_volume() <= 0.0
        {
            if let Some(key) = self.mono_guidance.clear() {
                ctx.audio.release_cue_with(key, 15);
            }
            return;
        }
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        if let Some(cue) = self.mono_guidance.tick(dt) {
            let gain = cue.gain(self.cue_loudness(ctx));
            ctx.audio.play_if_idle(cue.key(), gain, 0.0);
        }
    }
}

#[cfg(test)]
mod tests;
