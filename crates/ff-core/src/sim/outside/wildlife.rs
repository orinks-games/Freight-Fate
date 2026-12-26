//! Sparse wildlife calls beside the truck. This clock and its randomness
//! belong to ambience; ecology does not change the route or the truck.

use super::{DayPhase, OutsideConditions};
use crate::pyrandom::PyRandom;
use crate::sim::weather::WeatherKind;

const CALL_S: f64 = 4.0;
const MAX_SPEED_MPS: f64 = 22.0;
const MAX_TRAFFIC: f64 = 0.52;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WildlifeCall {
    Song,
    Hedge,
    Dove,
    Owl,
    Frog,
    Reed,
}

impl WildlifeCall {
    pub fn key(self) -> &'static str {
        match self {
            Self::Song => "ambient/song_near",
            Self::Hedge => "ambient/hedge_chirp",
            Self::Dove => "ambient/morning_dove",
            Self::Owl => "ambient/owl_distant",
            Self::Frog => "ambient/frog_bank",
            Self::Reed => "ambient/reed_call",
        }
    }

    fn gain(self) -> f64 {
        match self {
            Self::Owl => 0.53,
            Self::Frog | Self::Reed => 0.57,
            Self::Song | Self::Hedge | Self::Dove => 0.70,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WildlifeContext {
    pub conditions: OutsideConditions,
    pub rural: bool,
    pub wooded: bool,
    pub near_water: bool,
    pub quiet_stop: bool,
    pub enabled: bool,
    /// Signed wheel speed, in real metres per sitting second.
    pub speed_mps: f64,
    pub traffic: f64,
    pub glass: f64,
}

impl WildlifeContext {
    fn audible(self) -> bool {
        self.enabled
            && self.rural
            && self.speed_mps.abs() < MAX_SPEED_MPS
            && self.traffic < MAX_TRAFFIC
            && matches!(
                self.conditions.weather,
                WeatherKind::Clear | WeatherKind::Cloudy
            )
    }

    fn candidates(self) -> &'static [WildlifeCall] {
        use WildlifeCall::*;
        let temperature = self.conditions.temperature_c.filter(|t| t.is_finite());
        let warm_water =
            self.near_water && temperature.is_some_and(|temperature| temperature >= 14.0);
        let owl_habitat = (self.wooded || self.quiet_stop)
            && temperature.is_none_or(|temperature| temperature >= -15.0);
        match self.conditions.phase {
            DayPhase::Dawn if warm_water => &[Dove, Dove, Reed],
            DayPhase::Dawn if temperature.is_none_or(|temperature| temperature >= 1.0) => &[Dove],
            DayPhase::Day if warm_water => &[Song, Hedge, Reed],
            DayPhase::Day if temperature.is_none_or(|temperature| temperature >= 0.0) => {
                &[Song, Hedge]
            }
            DayPhase::Dusk | DayPhase::Night if warm_water && owl_habitat => &[Frog, Reed, Owl],
            DayPhase::Dusk | DayPhase::Night if warm_water => &[Frog, Reed],
            DayPhase::Dusk | DayPhase::Night if owl_habitat => &[Owl],
            _ => &[],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voice {
    pub call: WildlifeCall,
    pub gain: f64,
    /// Zero is ahead, positive angles clockwise from the windshield.
    pub azimuth: f64,
    pub pan: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WildlifeFrame {
    Quiet,
    Start(Voice),
    Move(Voice),
    Stop,
}

#[derive(Clone, Copy, Debug)]
struct Calling {
    call: WildlifeCall,
    seconds_left: f64,
    ahead_m: f64,
    right_m: f64,
}

impl Calling {
    fn voice(self, now: WildlifeContext) -> Voice {
        let distance = self.ahead_m.hypot(self.right_m);
        let angle = self.right_m.atan2(self.ahead_m);
        let window_gain = 0.24 + 0.76 * now.glass.clamp(0.0, 1.0);
        let speed_gain = 1.0 - (now.speed_mps.abs() / MAX_SPEED_MPS).powf(1.5);
        let traffic_gain = 1.0 - 0.7 * (now.traffic / MAX_TRAFFIC).clamp(0.0, 1.0);
        Voice {
            call: self.call,
            gain: self.call.gain()
                * window_gain
                * speed_gain
                * traffic_gain
                * (12.0 / distance.max(12.0)),
            azimuth: angle.to_degrees(),
            pan: 0.65 * angle.sin(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Phase {
    Waiting(f64),
    Calling(Calling),
}

#[derive(Clone, Debug)]
pub struct Wildlife {
    phase: Phase,
    rng: PyRandom,
}

impl Default for Wildlife {
    fn default() -> Self {
        Self::new(0)
    }
}

impl Wildlife {
    pub fn new(trip_seed: i64) -> Self {
        let mut rng = PyRandom::new_from_i64(trip_seed ^ 0x57_49_4c_44);
        let phase = Phase::Waiting(rng.uniform(5.0, 10.0));
        Self { phase, rng }
    }

    /// One update can start at most one call. Ineligible frames neither
    /// bank calls for later nor consume the wait on a stretch with no habitat.
    pub fn next(&mut self, now: WildlifeContext, dt: f64) -> WildlifeFrame {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        if !now.audible() {
            return self.interrupt();
        }
        match self.phase {
            Phase::Calling(mut call) => {
                call.seconds_left -= dt;
                if call.seconds_left <= 0.0 {
                    return self.interrupt();
                }
                call.ahead_m -= now.speed_mps * dt;
                self.phase = Phase::Calling(call);
                WildlifeFrame::Move(call.voice(now))
            }
            Phase::Waiting(left) => {
                let candidates = now.candidates();
                if candidates.is_empty() || dt == 0.0 {
                    return WildlifeFrame::Quiet;
                }
                if left > dt {
                    self.phase = Phase::Waiting(left - dt);
                    return WildlifeFrame::Quiet;
                }
                let call = *self.rng.choice(candidates);
                let side = if self.rng.random() < 0.65 { -1.0 } else { 1.0 };
                let ahead = self.rng.uniform(1.3, 1.9) * now.speed_mps + self.rng.uniform(1.5, 4.0);
                let call = Calling {
                    call,
                    seconds_left: CALL_S,
                    ahead_m: ahead,
                    right_m: side * self.rng.uniform(10.0, 21.0),
                };
                self.phase = Phase::Calling(call);
                WildlifeFrame::Start(call.voice(now))
            }
        }
    }

    /// Menus and changing conditions can cut a call. Resume at the normal
    /// cooldown instead of replaying part of the same recording.
    pub fn interrupt(&mut self) -> WildlifeFrame {
        if matches!(self.phase, Phase::Calling(_)) {
            self.phase = Phase::Waiting(self.rng.uniform(22.0, 48.0));
            WildlifeFrame::Stop
        } else {
            WildlifeFrame::Quiet
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dawn() -> WildlifeContext {
        WildlifeContext {
            conditions: OutsideConditions {
                phase: DayPhase::Dawn,
                temperature_c: Some(12.0),
                weather: WeatherKind::Clear,
            },
            rural: true,
            wooded: false,
            near_water: false,
            quiet_stop: false,
            enabled: true,
            speed_mps: 0.0,
            traffic: 0.0,
            glass: 1.0,
        }
    }

    #[test]
    fn species_follow_time_temperature_and_habitat() {
        use WildlifeCall::*;
        let mut now = dawn();
        assert_eq!(now.candidates(), &[Dove]);
        now.conditions.phase = DayPhase::Day;
        assert_eq!(now.candidates(), &[Song, Hedge]);
        now.conditions.phase = DayPhase::Dusk;
        assert!(now.candidates().is_empty());
        now.wooded = true;
        assert_eq!(now.candidates(), &[Owl]);
        now.wooded = false;
        now.quiet_stop = true;
        assert_eq!(now.candidates(), &[Owl]);
        now.near_water = true;
        assert_eq!(now.candidates(), &[Owl]);
        now.conditions.temperature_c = Some(19.0);
        assert_eq!(now.candidates(), &[Frog, Reed, Owl]);
        now.conditions.temperature_c = None;
        assert_eq!(now.candidates(), &[Owl]);
        now.conditions.temperature_c = Some(-20.0);
        assert!(now.candidates().is_empty());
    }

    #[test]
    fn a_passing_call_crosses_behind_the_driver_and_finishes_once() {
        let mut wildlife = Wildlife::new(31);
        let now = WildlifeContext {
            speed_mps: 15.0,
            ..dawn()
        };
        let WildlifeFrame::Start(front) = wildlife.next(now, 11.0) else {
            panic!("the first call begins before eleven quiet seconds");
        };
        assert!(front.azimuth.abs() < 90.0);
        let WildlifeFrame::Move(rear) = wildlife.next(now, 3.0) else {
            panic!("the four-second call can still be heard");
        };
        assert!(rear.azimuth.abs() > 90.0);
        assert_eq!(front.azimuth.signum(), rear.azimuth.signum());
        assert_eq!(rear.call, front.call);
        assert_eq!(wildlife.next(now, 1.0), WildlifeFrame::Stop);
        assert_eq!(wildlife.next(now, 20.0), WildlifeFrame::Quiet);
        assert!(matches!(wildlife.next(now, 30.0), WildlifeFrame::Start(_)));
    }

    #[test]
    fn a_parked_call_keeps_its_position_and_gains_level_when_the_window_opens() {
        let mut wildlife = Wildlife::new(17);
        let mut now = WildlifeContext {
            glass: 0.0,
            ..dawn()
        };
        let WildlifeFrame::Start(closed) = wildlife.next(now, 10.0) else {
            panic!("the parked call begins");
        };
        now.glass = 1.0;
        let WildlifeFrame::Move(open) = wildlife.next(now, 1.0) else {
            panic!("the same parked call is still active");
        };
        assert_eq!(closed.azimuth, open.azimuth);
        assert_eq!(closed.call, open.call);
        assert!(open.gain > 4.0 * closed.gain);
    }

    #[test]
    fn suppression_cuts_a_call_without_banking_any_while_conditions_are_poor() {
        let now = dawn();
        let rain = WildlifeContext {
            conditions: OutsideConditions {
                weather: WeatherKind::HeavyRain,
                ..now.conditions
            },
            ..now
        };
        for blocked in [
            rain,
            WildlifeContext {
                speed_mps: 31.0,
                ..now
            },
            WildlifeContext {
                traffic: 0.8,
                ..now
            },
            WildlifeContext {
                rural: false,
                ..now
            },
            WildlifeContext {
                enabled: false,
                ..now
            },
        ] {
            let mut wildlife = Wildlife::new(88);
            assert_eq!(wildlife.next(blocked, 300.0), WildlifeFrame::Quiet);
            assert!(matches!(wildlife.next(now, 10.0), WildlifeFrame::Start(_)));
            assert_eq!(wildlife.next(blocked, 0.5), WildlifeFrame::Stop);
            assert_eq!(wildlife.next(blocked, 300.0), WildlifeFrame::Quiet);
            assert_eq!(wildlife.next(now, 1.0), WildlifeFrame::Quiet);
        }
    }
}
