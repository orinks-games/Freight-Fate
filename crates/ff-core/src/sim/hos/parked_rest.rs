//! Whether the rest that just ended at a stop is still unbroken.
//!
//! Time in the truck on the road counts as on duty, parked or not, so the
//! first frame after a rest ends the off-duty stretch. A handover to the
//! co-driver is made from the wheel, so before this the berth time that
//! reached the hand-back was one shift's 10 or 11 hours, and the restart it
//! should have finished never came (roadmap, 2026-11-28).
//!
//! Owner ruling 2026-12-09: a straight handover from a parked truck with
//! the engine off keeps the count. While the truck has not moved and the
//! engine has not started since the rest ended, the rest is [`Held`]: the
//! clock as it stood when the rest ended rides along, and the parked
//! frames are booked on duty as before. A handover from there rejoins the
//! rest ([`HosClock::rejoin_rest`]): the parked minutes go back on as more
//! of the same rest. Driving, starting the engine or on-duty work break it,
//! as they always did.
//!
//! [`Held`]: ParkedRest::Held

use super::clock::HosClock;

/// The rest that just ended, while it can still be rejoined.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ParkedRest {
    /// No rest is held: the driver has been on duty since the last one,
    /// or there was none.
    #[default]
    Broken,
    /// A rest ended here and the truck has sat parked with the engine off
    /// since. `at_rest_end` is the clock as it stood then; `rest_ended_h`
    /// the absolute game hour it ended.
    Held {
        at_rest_end: Box<HosClock>,
        rest_ended_h: f64,
    },
}

/// What happens to the truck and the driver after a rest.
#[derive(Clone, Debug, PartialEq)]
pub enum ParkedRestEvent {
    /// The first parked frame after a rest: the clock still reads the rest
    /// (off duty or in the berth), the truck is stopped and the engine off.
    ParkedAfterRest { clock: Box<HosClock>, now_h: f64 },
    /// The engine started.
    EngineStarted,
    /// The truck moved.
    Moved,
    /// Work at the truck on duty: fuel, a walk-around, chains, a scale.
    OnDutyWork,
    /// The wheel went to the co-driver.
    HandedOver,
}

/// The rest a handover rejoins: the clock at the rest's end, and when it
/// ended.
#[derive(Clone, Debug, PartialEq)]
pub struct RejoinedRest {
    pub at_rest_end: Box<HosClock>,
    pub rest_ended_h: f64,
}

impl ParkedRest {
    /// The one place the state moves. A handover from [`Self::Held`]
    /// hands back the rest to rejoin.
    pub fn next(self, event: ParkedRestEvent) -> (Self, Option<RejoinedRest>) {
        match (self, event) {
            (held @ Self::Held { .. }, ParkedRestEvent::ParkedAfterRest { .. }) => (held, None),
            (Self::Broken, ParkedRestEvent::ParkedAfterRest { clock, now_h }) => (
                Self::Held {
                    at_rest_end: clock,
                    rest_ended_h: now_h,
                },
                None,
            ),
            (
                Self::Held {
                    at_rest_end,
                    rest_ended_h,
                },
                ParkedRestEvent::HandedOver,
            ) => (
                Self::Broken,
                Some(RejoinedRest {
                    at_rest_end,
                    rest_ended_h,
                }),
            ),
            (
                _,
                ParkedRestEvent::EngineStarted
                | ParkedRestEvent::Moved
                | ParkedRestEvent::OnDutyWork
                | ParkedRestEvent::HandedOver,
            ) => (Self::Broken, None),
        }
    }

    /// The agent server's name for the state.
    pub fn key(&self) -> &'static str {
        match self {
            Self::Broken => "broken",
            Self::Held { .. } => "held",
        }
    }

    pub fn is_held(&self) -> bool {
        matches!(self, Self::Held { .. })
    }
}

impl HosClock {
    /// Whether the clock's last entry is a rest: the driver has not gone
    /// on duty since.
    pub fn resting(&self) -> bool {
        self.status == "off_duty" || self.status == "sleeper_berth"
    }

    /// `rest` rejoined: the clock as the rest left it, with `minutes` more
    /// of the same rest, so the rest and what follows are one stretch.
    pub fn rejoin_rest(rest: &HosClock, minutes: f64) -> HosClock {
        let mut clock = rest.clone();
        if minutes > 0.0 {
            if clock.status == "sleeper_berth" {
                clock.sleeper(minutes);
            } else {
                clock.off_duty(minutes);
            }
        }
        clock
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::hos::{CycleEntry, DutyLog};

    fn rested() -> Box<HosClock> {
        let mut clock = HosClock::new();
        clock.drive(300.0);
        clock.off_duty(24.0 * 60.0);
        Box::new(clock)
    }

    fn parked(now_h: f64) -> ParkedRestEvent {
        ParkedRestEvent::ParkedAfterRest {
            clock: rested(),
            now_h,
        }
    }

    #[test]
    fn transition_table() {
        let held = || ParkedRest::Broken.next(parked(5.0)).0;
        // (from, event, to, rejoins)
        let rows: Vec<(ParkedRest, ParkedRestEvent, &str, bool)> = vec![
            (ParkedRest::Broken, parked(5.0), "held", false),
            (held(), parked(9.0), "held", false),
            (held(), ParkedRestEvent::HandedOver, "broken", true),
            (held(), ParkedRestEvent::EngineStarted, "broken", false),
            (held(), ParkedRestEvent::Moved, "broken", false),
            (held(), ParkedRestEvent::OnDutyWork, "broken", false),
            (
                ParkedRest::Broken,
                ParkedRestEvent::HandedOver,
                "broken",
                false,
            ),
            (
                ParkedRest::Broken,
                ParkedRestEvent::EngineStarted,
                "broken",
                false,
            ),
            (ParkedRest::Broken, ParkedRestEvent::Moved, "broken", false),
            (
                ParkedRest::Broken,
                ParkedRestEvent::OnDutyWork,
                "broken",
                false,
            ),
        ];
        for (from, event, to, rejoins) in rows {
            let label = format!("{} + {event:?}", from.key());
            let (next, rejoined) = from.next(event);
            assert_eq!(next.key(), to, "{label}");
            assert_eq!(rejoined.is_some(), rejoins, "{label}");
        }
    }

    #[test]
    fn a_second_parked_frame_keeps_the_first_rest_end() {
        let (state, _) = ParkedRest::Broken.next(parked(5.0));
        let (state, _) = state.next(parked(9.0));
        let (_, rejoined) = state.next(ParkedRestEvent::HandedOver);
        assert_eq!(rejoined.expect("held").rest_ended_h, 5.0);
    }

    #[test]
    fn rejoining_keeps_the_off_duty_count_toward_the_restart() {
        let rest = rested();
        let mut broken = (*rest).clone();
        broken.on_duty(2.0);
        assert_eq!(broken.restart_off_min, 0.0);
        let joined = HosClock::rejoin_rest(&rest, 2.0);
        assert_eq!(joined.restart_off_min, 24.0 * 60.0 + 2.0);
        assert!(joined.resting());
    }

    #[test]
    fn a_rejoined_rest_and_the_berth_after_it_finish_a_restart() {
        let mut rest = rested();
        rest.cycle_entries = vec![CycleEntry {
            end_min: rest.cycle_clock_min - 24.0 * 60.0,
            on_duty_min: 70.0 * 60.0,
        }];
        let mut joined = HosClock::rejoin_rest(&rest, 3.0);
        let before = joined.cycle_used_min();
        assert!(before > 0.0);
        joined.sleeper(11.0 * 60.0);
        assert!(joined.cycle_restarted_since(before));
    }

    #[test]
    fn the_logbook_shows_one_off_duty_stretch() {
        let mut log = DutyLog::new();
        log.record_exact("driving", 0.0, 5.0, "I-80", "");
        log.record_exact("off_duty", 5.0, 29.0, "Truck stop", "");
        log.record_exact("on_duty_not_driving", 29.0, 29.05, "Truck stop", "");
        log.rejoin_rest(29.0, 29.05);
        let rows: Vec<_> = log
            .segments
            .iter()
            .map(|s| (s.status.as_str(), s.start_hour, s.end_hour))
            .collect();
        assert_eq!(rows, vec![("driving", 0.0, 5.0), ("off_duty", 5.0, 29.05)]);
    }
}
