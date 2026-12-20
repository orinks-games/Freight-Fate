//! The slick stretch: whether the road under the truck is slick enough to
//! limit descent control, and whether the driver has been told so on this
//! stretch yet.
//!
//! "Low traction limits descent control." is a fact about the ice, not about
//! a grade. It used to be tied to descent control's own state, which lets go
//! between grades, so each new downgrade on the same icy road said it again:
//! about every 40 seconds on the alpha 14 sweep's icy Tacoma drive
//! (2026-12-11). Here it is said once a stretch, and a stretch ends only
//! after the road has had grip again for [`CHAIN_OFF_BARE_MI`], the bare road
//! the chain cue already takes to call a road bare.
//!
//! Neither number is new: [`SLICK_GRIP`] is the grip under which descent
//! control has always called its limit traction, and [`CHAIN_OFF_BARE_MI`] is
//! `chain_control`'s.

pub use crate::sim::chain_control::CHAIN_OFF_BARE_MI;

/// Grip under which descent control is limited by traction.
pub const SLICK_GRIP: f64 = 0.55;

/// Is the road slick for descent control at this grip?
pub fn is_slick(grip: f64) -> bool {
    grip < SLICK_GRIP
}

/// The road under the truck, against the traction line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum SlickStretch {
    /// The road has grip: the next slick patch is a new stretch.
    #[default]
    Grip,
    /// On a slick stretch. `told` once the traction line has been said.
    Slick { told: bool },
    /// Grip is back, for `grip_mi` of road so far. Slick again before
    /// [`CHAIN_OFF_BARE_MI`] is the same stretch.
    Regaining { told: bool, grip_mi: f64 },
}

/// What moves a [`SlickStretch`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SlickEvent {
    /// A frame of road: the truck's grip, and the miles it moved.
    Road { grip: f64, moved_mi: f64 },
    /// The traction line was said.
    Told,
}

impl SlickStretch {
    /// The one place the stretch moves.
    pub fn next(self, event: SlickEvent) -> SlickStretch {
        match (self, event) {
            (SlickStretch::Grip, SlickEvent::Road { grip, .. }) if is_slick(grip) => {
                SlickStretch::Slick { told: false }
            }
            (SlickStretch::Grip, _) => SlickStretch::Grip,
            (SlickStretch::Slick { told }, SlickEvent::Road { grip, moved_mi }) => {
                if is_slick(grip) {
                    SlickStretch::Slick { told }
                } else {
                    SlickStretch::Regaining {
                        told,
                        grip_mi: moved_mi.max(0.0),
                    }
                }
            }
            (SlickStretch::Regaining { told, grip_mi }, SlickEvent::Road { grip, moved_mi }) => {
                if is_slick(grip) {
                    SlickStretch::Slick { told }
                } else {
                    let grip_mi = grip_mi + moved_mi.max(0.0);
                    if grip_mi >= CHAIN_OFF_BARE_MI {
                        SlickStretch::Grip
                    } else {
                        SlickStretch::Regaining { told, grip_mi }
                    }
                }
            }
            (SlickStretch::Slick { .. }, SlickEvent::Told) => SlickStretch::Slick { told: true },
            (SlickStretch::Regaining { grip_mi, .. }, SlickEvent::Told) => {
                SlickStretch::Regaining {
                    told: true,
                    grip_mi,
                }
            }
        }
    }

    /// Has the traction line been said on this stretch?
    pub fn told(self) -> bool {
        match self {
            SlickStretch::Grip => false,
            SlickStretch::Slick { told } | SlickStretch::Regaining { told, .. } => told,
        }
    }

    /// The stretch's key for the agent server's status: `has_grip`, or
    /// `slick` or `regaining` with `_told` once the line has been said.
    pub fn label(self) -> &'static str {
        match (self, self.told()) {
            (SlickStretch::Grip, _) => "has_grip",
            (SlickStretch::Slick { .. }, false) => "slick_untold",
            (SlickStretch::Slick { .. }, true) => "slick_told",
            (SlickStretch::Regaining { .. }, false) => "regaining_untold",
            (SlickStretch::Regaining { .. }, true) => "regaining_told",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICE: f64 = 0.25;
    const DRY: f64 = 1.0;

    fn road(grip: f64, moved_mi: f64) -> SlickEvent {
        SlickEvent::Road { grip, moved_mi }
    }

    #[test]
    fn transition_table() {
        use SlickStretch::*;
        let rows: [(SlickStretch, SlickEvent, SlickStretch); 12] = [
            (Grip, road(DRY, 0.1), Grip),
            (Grip, road(ICE, 0.1), Slick { told: false }),
            (Grip, SlickEvent::Told, Grip),
            (
                Slick { told: false },
                SlickEvent::Told,
                Slick { told: true },
            ),
            (Slick { told: true }, road(ICE, 0.1), Slick { told: true }),
            (
                Slick { told: true },
                road(DRY, 0.1),
                Regaining {
                    told: true,
                    grip_mi: 0.1,
                },
            ),
            (
                Regaining {
                    told: true,
                    grip_mi: 0.2,
                },
                road(ICE, 0.1),
                Slick { told: true },
            ),
            (
                Regaining {
                    told: true,
                    grip_mi: 0.2,
                },
                road(DRY, 0.1),
                Regaining {
                    told: true,
                    grip_mi: 0.30000000000000004,
                },
            ),
            (
                Regaining {
                    told: true,
                    grip_mi: 0.45,
                },
                road(DRY, 0.05),
                Grip,
            ),
            (
                Regaining {
                    told: false,
                    grip_mi: 0.1,
                },
                SlickEvent::Told,
                Regaining {
                    told: true,
                    grip_mi: 0.1,
                },
            ),
            // The line's own number is the edge: at it, the road has grip.
            (Grip, road(SLICK_GRIP, 0.1), Grip),
            (
                Slick { told: true },
                road(SLICK_GRIP, 0.0),
                Regaining {
                    told: true,
                    grip_mi: 0.0,
                },
            ),
        ];
        for (from, event, to) in rows {
            assert_eq!(from.next(event), to, "{from:?} on {event:?}");
        }
    }

    /// Drive a list of (grip, miles) stretches in hundredth-mile frames, saying
    /// the line whenever a slick frame finds it unsaid; count the lines.
    fn lines_said(road_plan: &[(f64, f64)]) -> usize {
        let mut stretch = SlickStretch::default();
        let mut said = 0;
        for &(grip, miles) in road_plan {
            let frames = (miles / 0.01).round() as usize;
            for _ in 0..frames {
                stretch = stretch.next(road(grip, 0.01));
                if is_slick(grip) && !stretch.told() {
                    said += 1;
                    stretch = stretch.next(SlickEvent::Told);
                }
            }
        }
        said
    }

    #[test]
    fn one_icy_road_is_told_once_however_it_flickers() {
        // Slick grade, a short dry patch, slick grade again: one line.
        assert_eq!(lines_said(&[(ICE, 1.0), (DRY, 0.3), (ICE, 1.0)]), 1);
        assert_eq!(
            lines_said(&[(ICE, 1.0), (DRY, CHAIN_OFF_BARE_MI - 0.02), (ICE, 1.0)]),
            1
        );
        // Grip crossing the line back and forth every few hundred feet.
        let flicker: Vec<(f64, f64)> = (0..40)
            .map(|i| if i % 2 == 0 { (0.5, 0.05) } else { (0.6, 0.05) })
            .collect();
        assert_eq!(lines_said(&flicker), 1);
    }

    #[test]
    fn grip_for_the_bare_road_distance_ends_the_stretch() {
        assert_eq!(
            lines_said(&[(ICE, 1.0), (DRY, CHAIN_OFF_BARE_MI + 0.01), (ICE, 1.0)]),
            2
        );
    }
}
