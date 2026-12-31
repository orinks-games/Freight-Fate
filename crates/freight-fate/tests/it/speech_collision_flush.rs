//! A collision's lines, then an ordinary road line behind them.
//!
//! A collision speaks "Collision! Damage N percent." interrupting, and the
//! load report queued behind it. A limit change arriving a moment later
//! found the voice backed up past its wait, flushed, and handed back only
//! the newest protected line (the load report). The collision line itself,
//! mid-sentence, was purged and never came back (reproduced on dev,
//! 2026-12-30: an Important line 0.6 to 3.5 seconds after the collision
//! left between 17 and 98 percent of the collision line heard).

use ff_core::speech_pacing::SpeechCategory;
use freight_fate::app::testing::TestApp;
use freight_fate::app::SayEvent;
use freight_fate::playtest::harness::{PlaytestHarness, StartDelivery};
use freight_fate::states::driving::DrivingState;
use hearken::speech::EventPriority;

const COLLISION: &str = "Collision! Damage 14 percent. Cruise off.";
const LOAD: &str = "The load has shifted hard and is badly damaged, 41 percent. \
Damaged enough for a claim. The receiver will take it, and the carrier pays for what you broke. \
Brake and corner gently from here.";
const LIMIT: &str = "Speed limit raised to 55.";

/// The pacer's own length estimate (0.4 s plus 13 characters a second).
fn duration(text: &str) -> f64 {
    0.4 + text.chars().count() as f64 / 13.0
}

/// What a voice playing the calls in order would let the player hear:
/// each line's heard fraction, in delivery order. An interrupting call
/// purges whatever has not finished.
fn heard(calls: &[(f64, String, bool)]) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = Vec::new();
    // (index in out, start, duration)
    let mut queue: Vec<(usize, f64, f64)> = Vec::new();
    let mut clear_at = 0.0f64;
    for (at, text, interrupt) in calls {
        let at = *at;
        if *interrupt {
            for (index, start, length) in queue.drain(..) {
                let fraction = ((at - start) / length).clamp(0.0, 1.0);
                out[index].1 = fraction;
            }
            clear_at = at;
        } else {
            queue.retain(|(_, start, length)| start + length > at);
        }
        let start = clear_at.max(at);
        let length = duration(text);
        out.push((text.clone(), 1.0));
        queue.push((out.len() - 1, start, length));
        clear_at = start + length;
    }
    out
}

fn run(delay: f64) -> Vec<(String, f64)> {
    let mut app = TestApp::new();
    app.ctx.settings.sapi_events = true;
    let clock = app.fake_pacer_clock();
    let mut timed: Vec<(f64, String, bool)> = Vec::new();
    let take = |app: &TestApp, at: f64, timed: &mut Vec<(f64, String, bool)>| {
        for call in app.event_calls().into_iter().skip(timed.len()) {
            timed.push((at, call.0, call.1));
        }
    };
    app.ctx
        .say_event_with(COLLISION, SayEvent::new().category(SpeechCategory::Safety));
    app.ctx.say_event_with(
        LOAD,
        SayEvent::queued()
            .priority(EventPriority::Important)
            .key("cargo_condition")
            .category(SpeechCategory::Money),
    );
    take(&app, 0.0, &mut timed);
    for i in 1..=(delay * 10.0).round() as usize {
        let now = i as f64 / 10.0;
        clock.set(100.0 + now);
        app.ctx.update_event_voice_report();
        take(&app, now, &mut timed);
    }
    app.ctx.say_event_with(
        LIMIT,
        SayEvent::queued()
            .priority(EventPriority::Important)
            .category(SpeechCategory::Status),
    );
    take(&app, delay, &mut timed);
    for i in 1..=200 {
        let now = delay + i as f64 / 10.0;
        clock.set(100.0 + now);
        app.ctx.update_event_voice_report();
        take(&app, now, &mut timed);
    }
    app.shutdown();
    heard(&timed)
}

#[test]
fn a_line_after_a_collision_never_cuts_the_collision_line() {
    for delay in [0.2, 0.6, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 6.0, 9.0, 12.0] {
        let lines = run(delay);
        for line in [COLLISION, LOAD, LIMIT] {
            let deliveries: Vec<_> = lines.iter().filter(|(text, _)| text == line).collect();
            assert_eq!(
                deliveries.len(),
                1,
                "{line:?} reached the voice more than once at {delay} s: {lines:?}"
            );
            assert_eq!(
                deliveries[0].1, 1.0,
                "{line:?} was not heard whole at {delay} s: {lines:?}"
            );
        }
        let order: Vec<_> = lines.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(order, [COLLISION, LOAD, LIMIT], "at {delay} s");
    }
}

#[test]
fn a_held_turn_after_a_collision_beats_the_load_report_without_losing_it() {
    for collision_s in [duration(COLLISION) + 0.1, 7.0] {
        held_turn(collision_s);
    }
}

fn held_turn(collision_s: f64) {
    const TURN: &str = "Keep right for US-93 North.";
    let mut app = TestApp::new();
    app.ctx.settings.sapi_events = true;
    let clock = app.fake_pacer_clock();
    let report = |app: &mut TestApp, speaking| {
        app.speech_mut().set_voice_speaking(Some(speaking));
        app.ctx.update_event_voice_report();
    };
    app.ctx
        .say_event_with(COLLISION, SayEvent::new().category(SpeechCategory::Safety));
    report(&mut app, true);
    app.ctx.say_event_with(
        LOAD,
        SayEvent::queued()
            .priority(EventPriority::Important)
            .key("cargo_condition")
            .category(SpeechCategory::Money),
    );
    clock.advance(1.0);
    app.ctx.say_event_with(
        TURN,
        SayEvent::queued()
            .priority(EventPriority::Important)
            .category(SpeechCategory::Navigation),
    );
    assert_eq!(app.ctx.held_event_count(), 2);
    // Keep reporting while the voice speaks, including past the forced
    // release threshold on the slower pass.
    for _ in 0..((collision_s - 1.0) * 10.0).floor() as usize {
        clock.advance(0.1);
        report(&mut app, true);
    }
    assert_eq!(app.event_calls(), [(COLLISION.to_string(), true)]);
    report(&mut app, false);
    assert_eq!(
        app.event_calls(),
        [(COLLISION.to_string(), true), (TURN.to_string(), false)]
    );
    report(&mut app, true);
    clock.advance(duration(TURN) + 0.1);
    report(&mut app, false);
    assert_eq!(
        app.event_calls(),
        [
            (COLLISION.to_string(), true),
            (TURN.to_string(), false),
            (LOAD.to_string(), false)
        ]
    );
    assert_eq!(app.ctx.held_event_count(), 0);
    app.shutdown();
}

const TURN: &str = "Keep right for US-93 North.";
fn turn(app: &mut TestApp) {
    app.ctx.say_event_with(
        TURN,
        SayEvent::queued()
            .priority(EventPriority::Important)
            .category(SpeechCategory::Navigation),
    );
}

fn load(app: &mut TestApp) {
    app.ctx.say_event_with(
        LOAD,
        SayEvent::queued()
            .priority(EventPriority::Important)
            .key("cargo_condition")
            .category(SpeechCategory::Money),
    );
}

#[test]
fn gps_maneuver_beats_or_interrupts_cargo_on_both_voice_types() {
    use ff_core::sim::trip_models::{NavigationCue, TripEvent, TripEventData, TripEventKind};
    use ff_core::speech_text::SpokenMessage;
    for reporting in [false, true] {
        for rate in [13., 6.5] {
            for after in [false, true] {
                let mut h = PlaytestHarness::new();
                let clock = h.app.fake_pacer_clock();
                h.start_delivery(StartDelivery::named("Collision timing"));
                h.clear_speech();
                h.app.ctx.settings.sapi_events = true;
                h.app.ctx.event_pacer = freight_fate::speech::EventSpeechPacer::with_clock(
                    freight_fate::speech::PacerConfig {
                        chars_per_s: rate,
                        ..freight_fate::app::FF_PACER
                    },
                    clock.boxed(),
                );
                let length = |s: &str| 0.4 + s.chars().count() as f64 / rate;
                // Project actual playback from the voice calls. In reporting
                // cases feed that busy state back at ten frames a second.
                let mut until = 0.0_f64;
                let mut seen = 0;
                let mut trace = Vec::new();
                let at = if after {
                    length(COLLISION).ceil() + 1.0
                } else {
                    1.0
                };
                for i in 0..500 {
                    let now = i as f64 * 0.1;
                    // Leave startup readouts and their grace period behind.
                    clock.set(500.0 + now);
                    if i == 0 {
                        h.app.ctx.say_event_with(
                            COLLISION,
                            SayEvent::new().category(SpeechCategory::Safety),
                        );
                        if reporting {
                            h.app.speech_mut().set_voice_speaking(Some(true));
                            h.app.ctx.update_event_voice_report();
                        }
                        load(&mut h.app);
                    }
                    if now == at {
                        h.with_drive(|d, ctx| {
                            d.tutorial = None;
                            d.handle_trip_event(
                                ctx,
                                &TripEvent {
                                    kind: TripEventKind::GpsCue,
                                    message: SpokenMessage::new(TURN),
                                    data: TripEventData {
                                        cue: Some(NavigationCue::new(
                                            "junction",
                                            "maneuver",
                                            d.trip.position_mi,
                                            TURN,
                                            "",
                                        )),
                                        ..Default::default()
                                    },
                                },
                            );
                        });
                    }
                    if reporting {
                        h.app
                            .speech_mut()
                            .set_voice_speaking(Some(i == 0 || now < until));
                    }
                    h.app.ctx.update_event_voice_report();
                    for (text, cut) in h.app.event_calls().into_iter().skip(seen) {
                        seen += 1;
                        if cut {
                            until = now;
                        }
                        let start = until.max(now);
                        until = start + length(&text);
                        trace.push((text, (start * 100.).round() / 100., cut));
                    }
                }
                let first_idle = (length(COLLISION) * 10.).ceil() / 10.;
                let turn_start = at.max(first_idle);
                let load_start = ((turn_start + length(TURN)) * 10.).ceil() / 10.;
                let mut expected = vec![(COLLISION.to_string(), 0., true)];
                if after {
                    expected.push((LOAD.to_string(), first_idle, false));
                }
                expected.push((TURN.to_string(), turn_start, after));
                expected.push((LOAD.to_string(), load_start, false));
                assert_eq!(trace, expected, "reporting={reporting} rate={rate} at={at}");
                assert!(until <= 49.9);
                assert_eq!(h.app.ctx.held_event_count(), 0);
            }
        }
    }
}

#[test]
fn brake_beats_a_turn_and_the_interrupted_report_returns_only_once() {
    const BRAKE: &str = "Brake now! Stopped traffic.";
    for reporting in [false, true] {
        let mut app = TestApp::new();
        app.ctx.settings.sapi_events = true;
        let clock = app.fake_pacer_clock();
        load(&mut app);
        clock.advance(1.0);
        if reporting {
            app.speech_mut().set_voice_speaking(Some(true));
            app.ctx.update_event_voice_report();
        }
        app.ctx
            .say_event_with(BRAKE, SayEvent::new().category(SpeechCategory::Safety));
        turn(&mut app);
        turn(&mut app);
        load(&mut app);
        assert_eq!(
            app.event_calls(),
            [(LOAD.to_string(), false), (BRAKE.to_string(), true)]
        );
        for line in [BRAKE, TURN, LOAD] {
            clock.advance(duration(line) + 0.1);
            if reporting {
                app.speech_mut().set_voice_speaking(Some(false));
            }
            app.ctx.update_event_voice_report();
        }
        assert_eq!(app.event_lines(), [LOAD, BRAKE, TURN, LOAD]);
        assert_eq!(app.ctx.handed_back_count(LOAD), 1);
        assert_eq!(app.ctx.held_event_count(), 0);
    }
}

#[test]
fn advance_notice_does_not_cut_cargo_and_pause_discards_the_hand_back() {
    for separate in [false, true] {
        let mut app = TestApp::new();
        app.ctx.settings.sapi_events = separate;
        let clock = app.fake_pacer_clock();
        load(&mut app);
        clock.advance(1.0);
        app.ctx.say_event_with(
            "In one mile, keep right.",
            SayEvent::queued()
                .priority(EventPriority::Important)
                .category(SpeechCategory::NavigationAdvisory),
        );
        assert_eq!(app.ctx.held_event_count(), 1);
        turn(&mut app);
        assert_eq!(app.ctx.handed_back_count(LOAD), 1);
        app.ctx.pause_event_speech();
        app.ctx.resume_event_speech();
        clock.advance(30.0);
        app.ctx.update_event_voice_report();
        assert_eq!(app.ctx.held_event_count(), 0);
        let lines = if separate {
            app.event_lines()
        } else {
            app.main_lines()
        };
        assert_eq!(lines, [LOAD, TURN]);
    }
}

#[test]
fn busy_report_outlasts_the_estimate_and_quiet_retires_cargo() {
    const STOP: &str = "Stop at the booth.";
    for busy in [true, false] {
        let mut app = TestApp::new();
        app.ctx.settings.sapi_events = true;
        let clock = app.fake_pacer_clock();
        load(&mut app);
        clock.advance(if busy { duration(LOAD) + 2.0 } else { 2.0 });
        app.speech_mut().set_voice_speaking(Some(busy));
        app.ctx.update_event_voice_report();
        app.ctx.say_event_with(
            STOP,
            SayEvent::queued()
                .priority(EventPriority::Critical)
                .category(SpeechCategory::Navigation),
        );
        assert_eq!(
            app.event_calls(),
            [(LOAD.to_string(), false), (STOP.to_string(), busy)]
        );
        clock.advance(duration(STOP) + 0.1);
        app.speech_mut().set_voice_speaking(Some(false));
        app.ctx.update_event_voice_report();
        assert_eq!(
            app.event_lines().iter().filter(|s| *s == LOAD).count(),
            if busy { 2 } else { 1 }
        );
    }
}

/// Let the actual hazard deadline hit the truck. Keep impact speed and
/// fragility fixed so two different jobs can produce identical cargo speech.
fn impact(h: &mut PlaytestHarness) {
    h.with_drive(|d, ctx| {
        ctx.settings.automatic_emergency_braking = false;
        d.tutorial = None;
        d.trip.truck.cargo_fragility = 1.6;
        d.trip.truck.velocity_mps = 30.;
        d.hazard_deadline = Some(0.01);
        let before = d.trip.truck.damage_pct;
        d.update_hazard(ctx, 0.02);
        assert!(d.trip.truck.damage_pct > before);
        d.update_cargo_condition(ctx, 0.02);
        // Staying on the same rung must not generate a second report.
        d.update_cargo_condition(ctx, 0.02);
    });
}

#[test]
fn identical_damage_is_news_on_the_next_load() {
    let mut h = PlaytestHarness::new();
    let clock = h.app.fake_pacer_clock();
    h.start_delivery(StartDelivery::named("Two loads"));
    h.app.ctx.settings.sapi_events = true;
    let mut reports = Vec::new();
    for delivery in 0..2 {
        if delivery == 1 {
            h.app
                .ctx
                .event_pacer
                .note_spoken("Still active", Some("other"));
            h.settle_delivery_after_segment();
            h.select_menu_item_starting("Continue to ");
            h.depart_from_terminal(StartDelivery::default());
            assert!(h
                .app
                .ctx
                .event_pacer
                .is_repeat("Still active", Some("other"), false, None));
        }
        assert_eq!(
            h.app
                .ctx
                .profile
                .as_ref()
                .expect("career")
                .career
                .deliveries,
            delivery
        );
        assert_eq!(h.read_drive(|d| d.trip.truck.cargo_damage_pct), 0.);
        h.clear_speech();
        clock.advance(500.);
        impact(&mut h);
        for _ in 0..3 {
            clock.advance(40.);
            h.app.ctx.update_event_voice_report();
        }
        let lines = h.app.event_lines();
        assert_eq!(lines.len(), 2, "delivery {delivery}: {lines:?}");
        assert!(lines[0].starts_with("Collision!"));
        assert!(lines[1].contains("shifted hard"));
        reports.push(lines[1].clone());
    }
    assert_eq!(reports[0], reports[1]);

    // Neither returning to the wheel nor restoring this same load is a
    // new delivery. Get past the short text-only repeat window first.
    clock.advance(500.);
    h.with_drive(|d, ctx| {
        ctx.pause_event_speech();
        ctx.resume_event_speech();
        d.enter_drive(ctx);
        assert!(ctx
            .event_pacer
            .is_repeat(&reports[1], Some("cargo_condition"), false, None));
        let saved = d.snapshot(ctx);
        let mut resumed = DrivingState::from_snapshot(ctx, &saved).expect("resume delivery");
        resumed.enter_drive(ctx);
        assert_eq!(resumed.cargo_cue_at, d.cargo_cue_at);
        assert!(ctx
            .event_pacer
            .is_repeat(&reports[1], Some("cargo_condition"), false, None));
    });
}

#[test]
fn another_impact_replaces_the_interrupted_condition_on_the_same_load() {
    let mut h = PlaytestHarness::new();
    let clock = h.app.fake_pacer_clock();
    h.start_delivery(StartDelivery::named("Same load"));
    h.app.ctx.settings.sapi_events = true;
    h.clear_speech();
    clock.advance(500.);
    impact(&mut h);
    clock.advance(4.);
    h.app.ctx.update_event_voice_report();
    clock.advance(1.);
    impact(&mut h);
    for _ in 0..3 {
        clock.advance(40.);
        h.app.ctx.update_event_voice_report();
    }
    let lines = h.app.event_lines();
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert!(lines[0].starts_with("Collision!"));
    assert!(lines[1].contains("damaged, 32 percent"));
    assert!(lines[2].starts_with("Collision!"));
    assert!(lines[3].contains("ruined, 64 percent"));
    assert_eq!(h.app.ctx.held_event_count(), 0);
}
