//! The truck at the crossing it is approaching: the approach machine, the
//! activation it learns of, the hit, and the citation once the outcome is
//! known.

use super::super::approach::{ApproachEvent, TruckAtCrossing};
use super::super::schedule;
use super::super::signal::{Activation, ActivationEvent};
use super::super::train::{FPS_PER_MPH, FT_PER_MI};
use super::{RailEvent, RailInput, RailSim, MIN_WARNING_BEFORE_HIT_S};

impl RailSim {
    pub(super) fn run_approach(&mut self, input: &RailInput) {
        let pos = input.position_mi;
        let len_mi = input.truck_length_ft / FT_PER_MI;
        // The crossing the approach is about: the first one the truck's rear
        // has not cleared.
        let next = self
            .rail
            .crossings
            .iter()
            .position(|c| c.at_mi + len_mi > pos);
        if let Some(was) = self
            .approach_crossing
            .filter(|_| self.approach_crossing != next)
        {
            self.step_approach(ApproachEvent::Passed, None);
            self.approach_crossing = None;
            self.truck_cleared(was);
        }
        let Some(i) = next else {
            return;
        };
        let at = self.rail.crossings[i].at_mi;
        let ahead_ft = (at - pos) * FT_PER_MI;
        let reach = schedule::commit_ft(input.speed_mph).max(FT_PER_MI / 2.0);
        if self.approach == TruckAtCrossing::Clear && ahead_ft <= reach {
            self.approach_crossing = Some(i);
            self.step_approach(ApproachEvent::Near, Some(i));
        }
        if self.approach_crossing != Some(i) {
            return;
        }
        let signal = self.crossings[i].signal;
        // A signal that comes on with the cab already over the crossing asks
        // the truck to clear it, not to stop: no call, and no citation for
        // running it.
        let blocks = ahead_ft > 0.0 || self.approach.holding();
        if signal.active() && blocks {
            self.step_approach(ApproachEvent::SignalActive, Some(i));
        } else if !signal.active() {
            self.step_approach(ApproachEvent::SignalClear, Some(i));
        }
        // Ran the signal, then backed the front off the rails with it still
        // on: cited now, and held short again without a word.
        if self.approach == TruckAtCrossing::Ran && ahead_ft > 0.0 && signal.active() {
            self.step_approach(ApproachEvent::BackedOff, Some(i));
        }
        if input.speed_mph < 0.5 && ahead_ft > 0.0 {
            self.step_approach(ApproachEvent::Halted, Some(i));
        }
        let on_crossing = ahead_ft <= 0.0 && pos < at + len_mi;
        if on_crossing && signal.active() && blocks {
            self.step_approach(ApproachEvent::Entered, Some(i));
        }
        let told = self.crossings[i].activation.was_told();
        if on_crossing && signal.active() && !self.approach.holding() && !told {
            // The signal came on over the truck. Its train runs on the real
            // clock from here, so the warning is real seconds, and the cab
            // is told to clear the crossing once.
            let was = self.crossings[i].activation;
            self.activation_event(i, ActivationEvent::OnTheRails);
            if was == Activation::Idle {
                self.events
                    .push(RailEvent::ClearTheCrossing { crossing: i });
            }
            if let Some(id) = self.crossings[i].train {
                if !self.real_clock.contains(&id) {
                    self.real_clock.push(id);
                }
                // A train due sooner than the warning allows arrives at the
                // end of it instead.
                let need_s = MIN_WARNING_BEFORE_HIT_S - self.crossings[i].active_s;
                if let Some(t) = self.trains.iter_mut().find(|t| t.id == id) {
                    let fps = t.speed_mph.max(1.0) * FPS_PER_MPH;
                    let to_go_s = -t.head_s * t.dir / fps;
                    if !t.covers(0.0) && to_go_s >= 0.0 && to_go_s < need_s {
                        t.head_s = -t.dir * need_s * fps;
                    }
                }
            }
        }
        let train_on = self.crossings[i]
            .train
            .and_then(|id| self.trains.iter().find(|t| t.id == id))
            .is_some_and(|t| t.covers(0.0));
        // No train reaches a truck that has not had its warning: the call to
        // stop, or twenty seconds of the signal over a truck caught on the
        // rails.
        let warned = match self.crossings[i].activation {
            Activation::Told | Activation::Ran | Activation::Cited => true,
            Activation::Caught => self.crossings[i].active_s >= MIN_WARNING_BEFORE_HIT_S,
            Activation::Idle | Activation::Struck => false,
        };
        if warned && on_crossing && train_on && !self.crossings[i].collided {
            self.crossings[i].collided = true;
            self.activation_event(i, ActivationEvent::Hit);
            self.events.push(RailEvent::Collision { crossing: i });
        }
        if pos >= at + len_mi {
            self.step_approach(ApproachEvent::Passed, Some(i));
            self.approach_crossing = None;
            self.truck_cleared(i);
        }
    }

    fn step_approach(&mut self, event: ApproachEvent, crossing: Option<usize>) {
        let next = self.approach.next(event);
        if next == self.approach {
            return;
        }
        if let Some(c) = crossing {
            match next {
                // Backed off after running: held again, nothing said.
                TruckAtCrossing::MustStop if self.approach == TruckAtCrossing::Ran => {
                    self.activation_event(c, ActivationEvent::BackedOff);
                }
                TruckAtCrossing::MustStop => {
                    self.events.push(RailEvent::MustStop { crossing: c });
                    self.activation_event(c, ActivationEvent::StopCalled);
                }
                TruckAtCrossing::Stopped => self.events.push(RailEvent::Halted { crossing: c }),
                TruckAtCrossing::Released => self.events.push(RailEvent::Released { crossing: c }),
                // Nothing said or charged yet: the citation waits for the
                // outcome (`truck_cleared`).
                TruckAtCrossing::Ran => self.activation_event(c, ActivationEvent::Entered),
                _ => {}
            }
        }
        self.approach = next;
    }

    /// The truck's rear cleared crossing `i`.
    fn truck_cleared(&mut self, i: usize) {
        self.activation_event(i, ActivationEvent::Cleared);
    }

    /// Move crossing `i`'s activation. Leaving Ran by any way but a hit is
    /// the outcome the citation waited for: it is sent now, once.
    pub(super) fn activation_event(&mut self, i: usize, event: ActivationEvent) {
        let Some(state) = self.crossings.get_mut(i) else {
            return;
        };
        let was = state.activation;
        state.activation = was.next(event);
        if was.cites_on(state.activation) {
            self.events.push(RailEvent::RanSignal { crossing: i });
        }
    }
}
