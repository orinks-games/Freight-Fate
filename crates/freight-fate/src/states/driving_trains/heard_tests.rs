//! What a driver hears of the train lines at a crossing the truck runs, even
//! when a later line flushes the event voice. The capture records every
//! delivery but no timing; [`Voice`] replays the deliveries on the pacer's
//! clock and line lengths to say which were heard whole, cut while
//! speaking, or purged before a word.

use ff_core::sim::trains::route::Warning;
use ff_core::sim::trains::staged::staged_rail;
use ff_core::speech_pacing::SpeechCategory;

use crate::app::SayEvent;
use crate::playtest::breaker::{Rig, RigOptions, DT};
use crate::speech::EventPriority;
use crate::states::base::Key;

/// The fourth line, worded as the rig's road's own limit change.
const FLUSH_LINE: &str = "Speed limit raised to 55.";

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Heard {
    Whole,
    Cut,
    Purged,
}

/// One delivery on the event voice.
#[derive(Debug, Clone)]
pub(super) struct Line {
    pub text: String,
    start: f64,
    end: f64,
    pub heard: Heard,
}

/// The event voice as the pacer projects it: a queue, purged by an
/// interrupting delivery.
#[derive(Default)]
pub(super) struct Voice {
    pub lines: Vec<Line>,
}

impl Voice {
    fn deliver(&mut self, text: &str, interrupt: bool, now: f64, duration: f64) {
        let mut start = now;
        if interrupt {
            for line in self.lines.iter_mut().filter(|l| l.heard == Heard::Whole) {
                if line.start >= now {
                    line.heard = Heard::Purged;
                } else if line.end > now {
                    line.heard = Heard::Cut;
                }
            }
        } else if let Some(last) = self.lines.iter().rev().find(|l| l.heard == Heard::Whole) {
            start = start.max(last.end);
        }
        self.lines.push(Line {
            text: text.to_string(),
            start,
            end: start + duration,
            heard: Heard::Whole,
        });
    }

    /// How each delivery containing `phrase` was heard.
    pub fn of(&self, phrase: &str) -> Vec<Heard> {
        self.lines
            .iter()
            .filter(|l| l.text.contains(phrase))
            .map(|l| l.heard)
            .collect()
    }

    /// Whether `phrase` was heard whole exactly once.
    pub fn heard_once(&self, phrase: &str) -> bool {
        self.of(phrase)
            .iter()
            .filter(|h| **h == Heard::Whole)
            .count()
            == 1
    }

    pub fn summary(&self) -> Vec<(String, Heard)> {
        self.lines
            .iter()
            .map(|l| (l.text.clone(), l.heard))
            .collect()
    }
}

/// The run that ends in the hit: a gated crossing a mile up with a train
/// forced, the throttle held from 30 mph through the active signal.
pub(super) fn hit_rig(speech: &str) -> Rig {
    let mut rig = Rig::new(RigOptions::default());
    rig.app.ctx.settings.driving_speech = speech.to_string();
    let at = rig.drive.trip.position_mi + 1.0;
    let rail = staged_rail("rail_crossing", at, Warning::Gates).expect("a staged crossing");
    rig.drive.trip.set_route_rail(rail);
    rig.drive.trip.trains.sim.force_draw = true;
    rig.prepare(30.0, None);
    rig
}

/// The run that clears: the signal on and the train two minutes off, the
/// truck holding the throttle from 45 mph across the crossing.
pub(super) fn clear_rig(speech: &str) -> Rig {
    let mut rig = Rig::new(RigOptions::default());
    rig.app.ctx.settings.driving_speech = speech.to_string();
    let at = rig.drive.trip.position_mi + 0.45;
    let rail = staged_rail("rail_crossing", at, Warning::Gates).expect("a staged crossing");
    rig.drive.trip.set_route_rail(rail);
    rig.prepare(45.0, None);
    let plan = ff_core::sim::trains::schedule::Plan {
        consist: ff_core::sim::trains::train::Consist::Unit,
        speed_mph: 40.0,
        length_ft: 4_000.0,
        arrive_s: 120.0,
        clear_s: 0.0,
        wait_s: 0.0,
    };
    let sim = &mut rig.drive.trip.trains.sim;
    sim.place_crossing_train(0, plan, true, 1.0);
    sim.force_signal(0, ff_core::sim::trains::signal::CrossingSignal::Warning);
    // A patrol catches a run about one time in three, by a draw on the trip
    // seed and the crossing's mile: take the first seed it catches on.
    rig.drive.trip_seed = (0..)
        .find(|seed| {
            let key = format!("{seed}:signal-run:{at:.1}");
            ff_core::pyrandom::PyRandom::new_from_str(&key).random()
                < crate::states::driving_core::constants::SIGNAL_RUN_CATCH_CHANCE
        })
        .expect("a seed the patrol catches on");
    rig
}

/// Hold the throttle for twenty seconds, then coast; replay what the event
/// voice received over `seconds`. With `flush_after`, the moment a line
/// containing it reaches the voice, a fourth line arrives, as "Speed limit
/// raised to 55." does on the rig's road, to force a flush of the backlog.
pub(super) fn replay(mut rig: Rig, seconds: f64, flush_after: Option<&str>) -> (Rig, Voice) {
    rig.hold(Key::Up);
    let mut voice = Voice::default();
    let mut seen = 0;
    let mut flushed = flush_after.is_none();
    for frame in 0..((seconds / DT) as usize) {
        if frame == (20.0 / DT) as usize {
            rig.release(Key::Up);
        }
        rig.step(1, DT, None);
        seen = take_new(&mut rig, &mut voice, seen);
        let due = flush_after.is_some_and(|p| voice.lines.iter().any(|l| l.text.contains(p)));
        if due && !flushed {
            flushed = true;
            rig.app.ctx.say_event_with(
                FLUSH_LINE.to_string(),
                // Tagged as the road's own limit change is: road status.
                SayEvent::queued()
                    .priority(EventPriority::Important)
                    .category(SpeechCategory::Status),
            );
            seen = take_new(&mut rig, &mut voice, seen);
        }
    }
    assert!(flushed, "{flush_after:?} never reached the voice");
    (rig, voice)
}

fn take_new(rig: &mut Rig, voice: &mut Voice, seen: usize) -> usize {
    let calls = rig.app.event_calls();
    let now = rig.app.ctx.event_pacer.now();
    for (text, interrupt) in calls.get(seen..).unwrap_or(&[]) {
        let duration = rig.app.ctx.event_pacer.duration_s(text);
        voice.deliver(text, *interrupt, now, duration);
    }
    calls.len()
}
