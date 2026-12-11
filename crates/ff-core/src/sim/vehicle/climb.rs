//! Whether a stopped truck can pull away up the grade it is standing on.
//!
//! On glare ice a loaded rig can stand on a grade its drive tires cannot
//! climb: the most they can put down is less than gravity and rolling
//! resistance take away. Before this machine the truck simply sat there,
//! the speed keeper and cruise holding a throttle the tires could not use,
//! and nothing said why (Tacoma exit 135 in freezing rain, 4.1 percent,
//! 2026-12-10). The state is the one place that verdict moves, the driving
//! layer speaks once on entering it, and the agent server's `status`
//! reports it.
//!
//! The numbers are the truck's own: the drive wheels' traction limit at a
//! standstill (`TruckState::drive_traction_limit`) times the share an
//! assist holds while the tires grip (`ASSIST_TRACTION_MARGIN`), against
//! grade and rolling resistance at rest. The margin is the assists' reach,
//! and a driver's own foot does no better: past it the tires break loose
//! and spinning tires deliver less (`WHEELSPIN_KINETIC_FACTOR`, 0.88 in
//! Realistic, 0.96 in Chill), never more.

use super::traction::ASSIST_TRACTION_MARGIN;
use super::{TruckState, G};

/// Under this road speed the truck counts as standing on the grade.
pub const CLIMB_STALLED_MPH: f64 = 0.5;
/// Rolling forward faster than this, the truck is climbing whatever the
/// numbers said.
pub const CLIMB_MOVING_MPH: f64 = 2.0;
/// How far the reach must clear the pull before a stuck verdict lifts, so
/// a grade on the line does not flicker between the two.
const CLIMB_CLEAR_RATIO: f64 = 1.02;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClimbState {
    /// The drive wheels can move the truck from where it stands.
    #[default]
    Able,
    /// Stopped on an upgrade the drive wheels cannot pull it up.
    CannotClimb,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClimbEvent {
    pub speed_mph: f64,
    /// Rise over run under the truck; positive climbs.
    pub grade: f64,
    /// The most the drive wheels can put down from rest without spinning.
    pub reach_n: f64,
    /// Grade and rolling resistance at rest.
    pub pull_n: f64,
    /// Reverse is the driver backing off the grade, never a climb.
    pub reversing: bool,
}

impl ClimbState {
    pub fn next(&self, event: ClimbEvent) -> Self {
        if event.reversing || event.grade <= 0.0 || event.speed_mph > CLIMB_MOVING_MPH {
            return Self::Able;
        }
        match *self {
            Self::Able => {
                if event.speed_mph < CLIMB_STALLED_MPH && event.reach_n < event.pull_n {
                    Self::CannotClimb
                } else {
                    Self::Able
                }
            }
            Self::CannotClimb => {
                if event.reach_n >= event.pull_n * CLIMB_CLEAR_RATIO {
                    Self::Able
                } else {
                    Self::CannotClimb
                }
            }
        }
    }

    pub const fn cannot_climb(&self) -> bool {
        matches!(self, Self::CannotClimb)
    }

    pub const fn label(&self) -> &'static str {
        match self {
            Self::Able => "able",
            Self::CannotClimb => "cannot_climb",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        match label {
            "able" => Some(Self::Able),
            "cannot_climb" => Some(Self::CannotClimb),
            _ => None,
        }
    }
}

impl TruckState {
    /// This frame's climb event, from the truck as it stands.
    pub fn climb_event(&self) -> ClimbEvent {
        let weight = self.gross_mass_kg() * G;
        ClimbEvent {
            speed_mph: self.speed_mph(),
            grade: self.grade,
            reach_n: self.drive_traction_limit() * ASSIST_TRACTION_MARGIN,
            pull_n: weight * (self.grade.atan().sin() + self.specs.rolling_resistance),
            reversing: self.transmission.in_reverse(),
        }
    }

    pub fn cannot_climb(&self) -> bool {
        self.climb_state.cannot_climb()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn climb_transition_table() {
        // Loaded 80,000 lb rig on a 4.1 percent ramp, glazed: the reach is a
        // hair under the pull (see the Tacoma figures in the module doc).
        let glazed = ClimbEvent {
            speed_mph: 0.0,
            grade: 0.041,
            reach_n: 15_930.0,
            pull_n: 16_360.0,
            reversing: false,
        };
        let chained = ClimbEvent {
            reach_n: 39_800.0,
            ..glazed
        };
        let still_short = ClimbEvent {
            reach_n: 16_500.0,
            ..glazed
        };
        let rolling = ClimbEvent {
            speed_mph: 12.0,
            ..glazed
        };
        let creeping = ClimbEvent {
            speed_mph: 1.0,
            ..glazed
        };
        let level = ClimbEvent {
            grade: 0.0,
            ..glazed
        };
        let backing = ClimbEvent {
            reversing: true,
            ..glazed
        };
        let cases = [
            (
                "stopped short of the pull",
                ClimbState::Able,
                glazed,
                ClimbState::CannotClimb,
            ),
            (
                "rolling up it is climbing",
                ClimbState::Able,
                rolling,
                ClimbState::Able,
            ),
            (
                "a crawl is not a verdict yet",
                ClimbState::Able,
                creeping,
                ClimbState::Able,
            ),
            (
                "level ground never traps",
                ClimbState::Able,
                level,
                ClimbState::Able,
            ),
            (
                "backing is not a climb",
                ClimbState::Able,
                backing,
                ClimbState::Able,
            ),
            (
                "stays stuck while short",
                ClimbState::CannotClimb,
                glazed,
                ClimbState::CannotClimb,
            ),
            (
                "stays stuck inside the band",
                ClimbState::CannotClimb,
                still_short,
                ClimbState::CannotClimb,
            ),
            (
                "chains lift it",
                ClimbState::CannotClimb,
                chained,
                ClimbState::Able,
            ),
            (
                "moving again lifts it",
                ClimbState::CannotClimb,
                rolling,
                ClimbState::Able,
            ),
            (
                "backing off lifts it",
                ClimbState::CannotClimb,
                backing,
                ClimbState::Able,
            ),
            (
                "off the grade lifts it",
                ClimbState::CannotClimb,
                level,
                ClimbState::Able,
            ),
        ];
        for (label, start, event, expected) in cases {
            assert_eq!(start.next(event), expected, "{label}");
        }
    }

    #[test]
    fn labels_round_trip() {
        for state in [ClimbState::Able, ClimbState::CannotClimb] {
            assert_eq!(ClimbState::from_label(state.label()), Some(state));
        }
    }
}
