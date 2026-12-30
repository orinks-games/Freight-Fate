//! Road lines wait for a quiet voice.
//!
//! A voice that can say whether it is speaking (NVDA 2026.3 and later,
//! SAPI, OneCore) decides when the next road line is spoken. While it is
//! talking -- a road line, an info readout, or the screen reader's own
//! speech -- a new queued line is held here instead of being stacked in the
//! screen reader's queue. When the voice reports quiet, the most important
//! held line that is still true is spoken, and chatter that waited past its
//! budget is dropped instead of read late.
//!
//! Held chatter keeps the pacer's 3-second budget; a route line waits up
//! to 8 seconds; a queued critical line is never dropped and goes after 6
//! seconds even if the voice never falls quiet, and so does a route line
//! marked to keep (an exit countdown). Interrupting lines and lines
//! waiting on a delivery receipt go straight to the voice. Without reports we
//! use the projection only for the queue around a cargo report.

use ff_core::message_log::MessageCategory;

use crate::speech::{Cut, EventPriority, Protect, Valid};

use super::{Backlog, GameContext, SpeechCategory, TRANSCRIPT_TARGET};

/// How long an `Important` line may wait before its moment has passed.
/// Longer than chatter's budget, so a road instruction outlasts a readout
/// or two; past it, the road has moved on and usually says it again. The
/// owner's drive on 2026-11-03 heard "Construction zone ahead, cruise
/// easing to 55" spoken twelve seconds late, after a hazard brake, and
/// then again when cruise resumed.
const HELD_IMPORTANT_MAX_S: f64 = 8.0;

/// A queued `Critical` line is never dropped: past this wait it is spoken
/// behind whatever the voice is saying, quiet or not.
const HELD_CRITICAL_MAX_S: f64 = 6.0;

/// How long after a main-channel line is handed to a shared voice a quiet
/// report still counts as stale: the screen reader may not have started on
/// it yet. The pacer's start grace, for lines it never sees.
const MAIN_START_GRACE_S: f64 = 0.4;

/// The most waiting time a player-asked readout may excuse from a held
/// line's budget. A road line waits out a Clock or Route readout (about ten
/// seconds at a normal rate) without going stale, but a player reading
/// readout after readout does not hold the road back forever.
const HELD_READOUT_MAX_S: f64 = 15.0;

/// What the road voice has said about itself.
#[derive(Default)]
pub(crate) struct VoiceWatch {
    /// The voice has answered at least once since the event-voice setting
    /// last changed (the value is that setting), so it is asked every
    /// frame from then on: an info readout on the main channel must count
    /// as speech even when no road line is playing.
    answers_for: Option<bool>,
    /// Only while a keyed load report has the road voice to itself.
    pub(super) active_cargo: Option<String>,
    /// When the latest report was taken, on the pacer's clock.
    seen_at: f64,
    /// When the last main-channel line went to a voice shared with the
    /// road, on the pacer's clock.
    main_said_at: f64,
    /// Whether the last `[hold]` log line said the voice reports.
    logged: bool,
    /// A main-channel line on the shared voice has not yet been followed
    /// by a quiet report: the player is hearing a readout.
    readout_playing: bool,
    /// The previous frame's pacer time, to measure readout time.
    last_frame_at: Option<f64>,
    /// The latest kept lines handed to the voice, so one a readout cuts
    /// off stays in its countdown group when held again.
    kept_said: std::collections::VecDeque<(String, Option<&'static str>)>,
}

/// How many delivered kept lines `VoiceWatch::kept_said` remembers.
const KEPT_SAID_MAX: usize = 4;

/// One road line after the speech ladder and the repeat checks, ready for
/// the voice.
pub(crate) struct EventLine {
    pub text: String,
    pub priority: EventPriority,
    pub interrupt: bool,
    pub protect: Protect,
    pub valid: Option<Valid>,
    pub key: Option<String>,
    pub receipt: bool,
    pub review: bool,
    /// Never dropped for age; goes like a queued critical line.
    pub keep: bool,
    /// A newer held line in the same group replaces this one.
    pub group: Option<&'static str>,
}

impl EventLine {
    pub(super) fn precedes_cargo(&self, category: Option<SpeechCategory>) -> bool {
        self.priority == EventPriority::Critical
            || (self.priority == EventPriority::Important
                && category == Some(SpeechCategory::Navigation))
    }
}

/// A line held for a quiet voice, and when it was raised.
pub(crate) struct HeldEvent {
    line: EventLine,
    raised_at: f64,
    /// Seconds of that wait spent behind a player-asked readout, which do
    /// not count against the line's budget (up to `HELD_READOUT_MAX_S`).
    readout_s: f64,
}

impl GameContext {
    fn cargo_index(&self) -> Option<usize> {
        self.held_events
            .iter()
            .position(|h| h.line.key.as_deref() == Some("cargo_condition"))
    }

    /// Never infer quiet from elapsed time over a live busy report.
    pub(super) fn road_busy(&mut self) -> bool {
        if self.event_pacer.voice_reporting() {
            !self.road_voice_quiet()
        } else {
            self.event_pacer.busy()
        }
    }

    pub(super) fn cargo_playing(&mut self) -> bool {
        self.voice_watch.active_cargo.is_some() && self.road_busy()
    }

    /// Keep cargo out of an opaque backend queue where a later turn
    /// could neither pass it nor interrupt it safely. Keep ordinary lines
    /// behind it here too, so interrupting cargo cannot purge them.
    pub(super) fn should_hold_event(&mut self, line: &EventLine) -> bool {
        if line.interrupt || line.receipt {
            return false;
        }
        if self.event_pacer.voice_reporting() {
            return !self.held_events.is_empty() || !self.road_voice_quiet();
        }
        self.cargo_index().is_some()
            || self.cargo_playing()
            || (line.key.as_deref() == Some("cargo_condition") && self.event_pacer.busy())
    }

    /// A turn or emergency cut the load report. Reuse its key so a newer
    /// condition can replace it, and don't add a second review entry.
    pub(super) fn restore_cargo(&mut self, text: String) {
        if self.cargo_index().is_some() {
            return;
        }
        self.note_handed_back(&text);
        let raised_at = self.event_pacer.now();
        self.held_events.push_front(HeldEvent {
            raised_at,
            readout_s: 0.0,
            line: EventLine {
                text,
                priority: EventPriority::Important,
                interrupt: false,
                protect: Protect::Yes,
                valid: None,
                key: Some("cargo_condition".into()),
                receipt: false,
                review: false,
                keep: false,
                group: None,
            },
        });
    }

    /// Queue a line for the quiet voice. A newer line about the same
    /// condition (the same key or group) replaces the older one, and the
    /// same words already waiting are not held twice.
    pub(super) fn hold_event(&mut self, line: EventLine, category: Option<SpeechCategory>) {
        if self
            .held_events
            .iter()
            .any(|held| held.line.text == line.text)
        {
            return;
        }
        if let Some(key) = line.key.as_deref() {
            self.held_events
                .retain(|held| held.line.key.as_deref() != Some(key));
        }
        if let Some(group) = line.group {
            self.held_events
                .retain(|held| held.line.group != Some(group));
        }
        log::info!(target: TRANSCRIPT_TARGET, "[hold] {}", line.text);
        let raised_at = self.event_pacer.now();
        // While a collision is speaking, a long load report would
        // outlast a turn's eight-second wait. Put an actionable direction
        // before the report, keeping the displaced report for the driver.
        // Advance notices and ordinary status lines keep their places.
        let index = if line.precedes_cargo(category) {
            self.cargo_index().unwrap_or(self.held_events.len())
        } else {
            self.held_events.len()
        };
        self.held_events.insert(
            index,
            HeldEvent {
                line,
                raised_at,
                readout_s: 0.0,
            },
        );
    }

    /// Per-frame: speak the next held line once the voice is quiet.
    ///
    /// Without reports, drain as before except around a load report.
    /// There, use projected idle in place of reported quiet so a later
    /// maneuver can still pass cargo without cutting the damage total.
    pub(super) fn release_held_event(&mut self) {
        if self.held_events.is_empty() {
            return;
        }
        if self.event_pacer.voice_reporting() {
            self.drop_stale_held();
        } else if self.cargo_index().is_some() || self.cargo_playing() {
            self.held_events
                .retain(|h| h.line.valid.as_ref().is_none_or(|valid| valid()));
        } else {
            while let Some(held) = self.held_events.pop_front() {
                self.deliver_event(held.line, Backlog::FlushIfStale);
            }
            return;
        }
        self.release_overdue_critical();
        if self.road_busy() {
            return;
        }
        if let Some(index) = self.next_held_index() {
            if let Some(held) = self.held_events.remove(index) {
                self.deliver_event(held.line, Backlog::FlushIfStale);
            }
        }
    }

    /// Drop held lines whose moment has passed: chatter older than its
    /// wait budget, an `Important` line older than `HELD_IMPORTANT_MAX_S`,
    /// and anything its own check says is no longer true. A `Critical` line
    /// is never dropped for age.
    fn drop_stale_held(&mut self) {
        let now = self.event_pacer.now();
        let ambient_budget = self.event_pacer.wait_budget_s(EventPriority::Ambient);
        let mut kept = std::collections::VecDeque::with_capacity(self.held_events.len());
        while let Some(held) = self.held_events.pop_front() {
            // The owner's third drive (2026-11-03) lost "Exit traffic, 2
            // miles. Hold right" and a 5-mile scale notice to a ten-second
            // Clock readout: chatter's 3-second budget is for waiting on
            // other road lines, not on an answer the player asked for.
            let waited = now - held.raised_at - held.readout_s;
            let untrue = held.line.valid.as_ref().is_some_and(|valid| !valid());
            let stale = match held.line.priority {
                // A load condition remains true until the next one
                // replaces it. Unlike a countdown it needn't force its
                // way into the voice after six seconds.
                _ if held.line.keep || held.line.key.as_deref() == Some("cargo_condition") => false,
                EventPriority::Ambient => waited > ambient_budget,
                EventPriority::Important => waited > HELD_IMPORTANT_MAX_S,
                EventPriority::Critical => false,
            };
            if untrue || stale {
                log::info!(
                    target: TRANSCRIPT_TARGET,
                    "[hold] dropped after {waited:.1}s: {}",
                    held.line.text
                );
                if held.line.review && !untrue {
                    self.message_log
                        .add(&held.line.text, MessageCategory::Event);
                }
                continue;
            }
            kept.push_back(held);
        }
        self.held_events = kept;
    }

    /// The most important held line, oldest first among equals.
    fn next_held_index(&self) -> Option<usize> {
        self.held_events
            .iter()
            .enumerate()
            .max_by(|(ia, a), (ib, b)| {
                a.line
                    .priority
                    .cmp(&b.line.priority)
                    .then_with(|| ib.cmp(ia))
            })
            .map(|(index, _)| index)
    }

    /// A `Critical` or kept line held past `HELD_CRITICAL_MAX_S` goes now,
    /// queued behind whatever the voice is saying. Flushing here would cut
    /// the very speech these overdue lines are meant to wait behind.
    fn release_overdue_critical(&mut self) {
        let now = self.event_pacer.now();
        let overdue = self.held_events.iter().position(|held| {
            (held.line.priority == EventPriority::Critical || held.line.keep)
                && now - held.raised_at > HELD_CRITICAL_MAX_S
        });
        if let Some(index) = overdue {
            if let Some(held) = self.held_events.remove(index) {
                self.deliver_event(held.line, Backlog::QueueBehindVoice);
            }
        }
    }

    /// Log once when the road voice starts or stops reporting whether it
    /// is speaking, so a session log says whether holding was in play.
    pub(super) fn note_voice_reporting(&mut self) {
        let reporting = self.event_pacer.voice_reporting();
        if reporting != self.voice_watch.logged {
            self.voice_watch.logged = reporting;
            let voice = if self.settings.sapi_events {
                self.speech.event_backend_name()
            } else {
                self.speech.backend_name()
            };
            log::info!(
                target: TRANSCRIPT_TARGET,
                "[hold] {voice} {} whether it is speaking",
                if reporting { "reports" } else { "stopped reporting" }
            );
        }
    }

    /// Per-frame: let the road voice correct the pacer's estimate when it
    /// can say whether it is speaking (NVDA 2026.3 and later, SAPI,
    /// OneCore), then speak the next held line if it is quiet. The threaded
    /// sink answers from its last report, so the frame never waits on the
    /// screen reader.
    pub fn update_event_voice_report(&mut self) {
        let sapi_events = self.settings.sapi_events;
        if self
            .voice_watch
            .answers_for
            .is_some_and(|s| s != sapi_events)
        {
            self.voice_watch.answers_for = None;
        }
        if self.event_pacer.wants_voice_report()
            || !self.held_events.is_empty()
            || self.voice_watch.answers_for.is_some()
        {
            // Ask the voice the road lines are spoken by. With the SAPI
            // event voice off they go to the main voice, and the idle event
            // voice beside it would always answer quiet (owner's NVDA
            // 2026.3 drive, 2026-11-03).
            let report = if sapi_events {
                self.speech.event_voice_report()
            } else {
                self.speech.main_voice_report()
            };
            if let Some(report) = report {
                let age = report.age.as_secs_f64();
                self.voice_watch.answers_for = Some(sapi_events);
                self.voice_watch.seen_at = self.event_pacer.now() - age;
                self.event_pacer.observe_voice(report.speaking, age);
            }
        }
        if !self.cargo_playing() {
            self.voice_watch.active_cargo = None;
        }
        self.note_voice_reporting();
        self.excuse_readout_time();
        self.release_held_event();
    }

    /// Credit held lines with the frame's time while a readout plays.
    fn excuse_readout_time(&mut self) {
        let now = self.event_pacer.now();
        let elapsed = self
            .voice_watch
            .last_frame_at
            .map_or(0.0, |last| (now - last).max(0.0));
        self.voice_watch.last_frame_at = Some(now);
        if self.voice_watch.readout_playing && self.road_voice_quiet() {
            self.voice_watch.readout_playing = false;
        }
        if !self.voice_watch.readout_playing || !self.event_pacer.voice_reporting() {
            return;
        }
        for held in &mut self.held_events {
            held.readout_s = (held.readout_s + elapsed).min(HELD_READOUT_MAX_S);
        }
    }

    /// Note a main-channel line handed to the voice. When that voice also
    /// carries the road, a readout is speech the road lines must wait for,
    /// though the pacer never sees it (owner's second NVDA 2026.3 drive,
    /// 2026-11-03: a held line went out the instant Clock was pressed).
    pub(super) fn note_main_said(&mut self) {
        if self.event_voice_shares_main() {
            self.voice_watch.active_cargo = None;
            self.voice_watch.main_said_at = self.event_pacer.now();
            self.voice_watch.readout_playing = true;
        }
    }

    /// Hand back a road line an info readout cut on the shared voice.
    ///
    /// A voice that reports on itself gets the line held until the readout
    /// ends, like any road line raised during one. Queued straight behind
    /// the readout instead, it sat in the screen reader's queue where the
    /// next Brake line purged it, and the pacer, counting the readout's
    /// time as the line playing, ruled it mostly heard: "Construction, 6
    /// miles. Merge right" was lost after 1.3 seconds of it (owner's NVDA
    /// drives, 2026-11-03). Held, it goes once the voice is quiet, after
    /// the Brake line if one came. A voice that cannot report gets the
    /// line queued behind the readout, as before.
    pub(super) fn hand_back_after_readout(&mut self, cut: Cut, covers_group: Option<&str>) {
        let kept = self
            .voice_watch
            .kept_said
            .iter()
            .rev()
            .find(|(said, _)| *said == cut.0);
        let keep = kept.is_some();
        let group = kept.and_then(|(_, group)| *group);
        // The readout itself can give the driver the same instruction
        // with a fresher distance. Never replay the earlier one after it.
        if group.is_some() && group == covers_group {
            return;
        }
        if !self.event_pacer.voice_reporting() {
            self.requeue_cut_event(cut);
            return;
        }
        let (text, priority) = cut;
        log::info!(target: TRANSCRIPT_TARGET, "[pacer] cut line held for the readout: {text}");
        self.note_handed_back(&text);
        // A newer call may already be waiting when a readout cuts off
        // the one that was speaking. Never replace it with the older one.
        if group.is_some_and(|group| self.holds_group(group)) {
            return;
        }
        self.hold_event(
            EventLine {
                text,
                priority,
                interrupt: false,
                protect: Protect::Yes,
                valid: None,
                key: None,
                receipt: false,
                review: false,
                keep,
                group,
            },
            None,
        );
    }

    /// Remember a kept line handed to the voice (see `hand_back_after_readout`).
    pub(super) fn note_kept_delivered(&mut self, text: &str, group: Option<&'static str>) {
        let said = &mut self.voice_watch.kept_said;
        if said.len() == KEPT_SAID_MAX {
            said.pop_front();
        }
        said.push_back((text.to_string(), group));
    }

    /// A road line went to the voice: from here the wait is on the road,
    /// not on the readout, so it counts against held lines again (a Brake
    /// line cutting into a readout kept excusing a held speed callout).
    pub(super) fn note_road_line_delivered(&mut self) {
        self.voice_watch.readout_playing = false;
    }

    /// Quiet by a report taken after the last line either channel handed
    /// to the road voice had time to start.
    fn road_voice_quiet(&mut self) -> bool {
        self.event_pacer.voice_quiet()
            && self.voice_watch.seen_at >= self.voice_watch.main_said_at + MAIN_START_GRACE_S
    }

    /// Whether a line in `group` is still waiting for the voice.
    pub fn holds_group(&self, group: &str) -> bool {
        self.held_events
            .iter()
            .any(|held| held.line.group == Some(group))
    }

    /// A stop can open short of its map point. Its approach is over.
    pub(crate) fn discard_held_group(&mut self, group: &str) {
        self.held_events
            .retain(|held| held.line.group != Some(group));
    }

    /// How many road lines are waiting for the voice to fall quiet.
    pub fn held_event_count(&self) -> usize {
        self.held_events.len()
    }
}
