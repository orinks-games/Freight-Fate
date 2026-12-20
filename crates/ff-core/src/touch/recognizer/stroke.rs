//! What a single finger looks like it is doing so far, for a screen that
//! listens to the raw finger as well: the talking keyboard names keys only
//! once the finger is plainly finding one, so a flick across the keys stays
//! silent, the way TalkBack waits to see whether a touch is a gesture.

use super::geometry::Direction;
use super::{Phase, Recognizer};

/// One finger's stroke, as far as the recognizer can tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stroke {
    /// Down for less than the flick window and not yet travelled a flick's
    /// distance: it may still become a flick.
    Undecided,
    /// It has travelled a flick's distance up or down and is still inside
    /// the flick window: lifting now would be a flick up or down.
    Flicking,
    /// Anything else: resting, sliding sideways, or slow enough to have
    /// become a hold. A flick up or down can no longer start it.
    Exploring,
}

impl Recognizer {
    /// What finger `id` is doing at time `t`, while it is the only finger
    /// down. With more fingers, or none, it is [`Stroke::Exploring`].
    pub fn stroke(&self, id: i64, t: f64) -> Stroke {
        match &self.phase {
            Phase::One {
                id: first,
                crossing: Some(crossing),
                ..
            } if *first == id => match crossing.direction {
                Direction::Up | Direction::Down => Stroke::Flicking,
                Direction::Left | Direction::Right => Stroke::Exploring,
            },
            Phase::One {
                id: first, began, ..
            } if *first == id && t - began < self.tuning.flick_s => Stroke::Undecided,
            _ => Stroke::Exploring,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_touch_is_undecided_for_the_flick_window_then_exploring() {
        let mut r = Recognizer::default();
        r.down(1, 100.0, 100.0, 10.0);
        assert_eq!(r.stroke(1, 10.0), Stroke::Undecided);
        assert_eq!(r.stroke(1, 10.1), Stroke::Undecided);
        r.tick(10.2);
        assert_eq!(r.stroke(1, 10.2), Stroke::Exploring);
        assert_eq!(r.stroke(2, 10.0), Stroke::Exploring, "another finger");
    }

    #[test]
    fn a_fast_stroke_up_or_down_is_flicking_and_sideways_is_exploring() {
        for (dx, dy, stroke) in [
            (0.0, -40.0, Stroke::Flicking),
            (0.0, 40.0, Stroke::Flicking),
            (40.0, 0.0, Stroke::Exploring),
            (-40.0, 0.0, Stroke::Exploring),
        ] {
            let mut r = Recognizer::default();
            r.down(1, 100.0, 100.0, 10.0);
            r.moved(1, 100.0 + dx, 100.0 + dy, 10.05);
            assert_eq!(r.stroke(1, 10.05), stroke, "{dx}, {dy}");
        }
    }

    #[test]
    fn a_slow_stroke_up_becomes_a_hold_and_explores() {
        let mut r = Recognizer::default();
        r.down(1, 100.0, 100.0, 10.0);
        r.moved(1, 100.0, 60.0, 10.05);
        assert_eq!(r.stroke(1, 10.05), Stroke::Flicking);
        // The finger stops: the flick window closes and it is a hold.
        r.tick(10.5);
        assert_eq!(r.stroke(1, 10.5), Stroke::Exploring);
    }

    #[test]
    fn two_fingers_are_not_a_stroke() {
        let mut r = Recognizer::default();
        r.down(1, 100.0, 100.0, 10.0);
        r.down(2, 200.0, 100.0, 10.01);
        assert_eq!(r.stroke(1, 10.01), Stroke::Exploring);
    }
}
