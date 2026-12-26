//! Full bunk sleep and sleeper berth splits at a route stop.

use super::*;
use crate::states::driving_rest_states::bunk_sleep::BunkSleep;

impl RestStopState {
    pub(super) fn sleeper_split_rest(&mut self, ctx: &mut GameContext, hours: i64) {
        if self.confirm_sleep(ctx, SleepChoice::Sleeper(hours), 0.0) {
            return;
        }
        let Some(text) = self.driving.clone().with(ctx, |d, ctx| {
            let minutes = (hours * 60) as f64;
            let (engine_off, bunk) = BunkSleep::sleep(d, ctx, minutes);
            settle_lift_before_sleep(d, ctx);
            let completed = hos_mut_of(ctx).sleeper_split_rest(minutes);
            let full_reset = hos_of(ctx)
                .history
                .last()
                .is_some_and(|event| event.source == "full_reset");
            {
                let p = profile_mut_of(ctx);
                let nominal = if full_reset {
                    hos::rest_sleep(p.fatigue, minutes)
                } else {
                    hos::rest_sleeper_split(p.fatigue, minutes, completed)
                };
                p.fatigue = bunk.as_ref().map_or(nominal, |result| {
                        if full_reset {
                            result.full_fatigue_after(p.fatigue, minutes)
                        } else {
                            result.split_fatigue_after(p.fatigue, nominal)
                        }
                    });
            }
            let mode = ctx.settings.hos_mode.clone();
            let status = if full_reset {
                format!("{} ", hos::hours_reset_text(&mode, false))
            } else if completed {
                format!("Sleeper split credited. {} ", hos_of(ctx).summary(&mode))
            } else {
                // A rest that did NOT reset the shift leads with that
                // consequence: the old wording buried "split pending" in one
                // clause and the owner drove into a window violation
                // believing he had hours left (2026-07-24). The countdown
                // warnings re-arm too, so the 60- and 30-minute window calls
                // speak again after waking.
                hos_mut_of(ctx).re_arm_warnings();
                let pending = hos_of(ctx)
                    .split_pending_spoken()
                    .unwrap_or("Sleeper berth rest recorded.")
                    .to_string();
                if hos::HOS_NON_ENFORCED_MODES.contains(&mode.as_str()) {
                    format!("{pending} ")
                } else if !hos::says_on_duty(&mode) {
                    // Relaxed has no work day to report (Orinks, 2026-12-09).
                    format!("This sleep did not reset your hours. {pending} ")
                } else {
                    let duty_limit = hos::limits(&mode).map(|(_, duty, _)| duty).unwrap_or(0.0);
                    let duty_left_h = (duty_limit - hos_of(ctx).duty_min).max(0.0) / 60.0;
                    let window = if duty_left_h <= 0.0 {
                        let night = full_night_of(ctx, d);
                        let canadian_reset = night == FullNight::EightHours;
                        let reset = match (hos_of(ctx).reset_minutes_left(night), canadian_reset) {
                            (Some(left), false) => format!(
                                "sleep {} more here to finish a 10-hour reset",
                                hos::duration_text(left / 60.0)
                            ),
                            (Some(left), true) => format!(
                                "sleep {} more here to finish an 8-hour reset",
                                hos::duration_text(left / 60.0)
                            ),
                            (None, false) => "take a full 10-hour reset".to_string(),
                            (None, true) => "take a full 8-hour reset".to_string(),
                        };
                        format!(
                            "Warning: this sleep did not reset your hours, and your work day \
                             is over. Finish the split or {reset} before driving. "
                        )
                    } else {
                        let closes = clock_text((d.trip.local_hour() + duty_left_h) % 24.0);
                        if minutes >= hos::SPLIT_LONG_MIN {
                            // The long half of a split stops the duty window
                            // while it runs (FMCSA 395.1(g)(1)(iii)(B)), so
                            // the driver wakes with the hours they went to
                            // bed with, and is told so.
                            format!(
                                "This sleep did not reset your hours, but your work day paused \
                                 while you slept. It ends in {}, at {closes}. ",
                                hos::hours_text(duty_left_h * 60.0)
                            )
                        } else {
                            format!(
                                "This sleep did not reset your hours. Your work day ends in {}, \
                                 at {closes}. ",
                                hos::hours_text(duty_left_h * 60.0)
                            )
                        }
                    };
                    format!("{window}{pending} ")
                }
            };
            let bunk_text = bunk.as_ref().map_or_else(String::new, |result| result.wake_text(ctx));
            format!(
                "{engine_off}You slept {hours} hours in the sleeper berth. It is {}. {status}{}{bunk_text}{}",
                clock_text(d.trip.local_hour()),
                deadline_text(d, ctx),
                wake_air_instruction(d)
            )
        }) else {
            return;
        };
        self.save_here(ctx, true);
        ctx.audio.play("ui/notify");
        ctx.say(&text);
        // No Five-by-Two here: the badge is a full ten hours asleep in the
        // lot, and a split rest is the night broken in two.
        ctx.award_restart_badges(false);
        self.refresh(ctx, true);
    }

    pub(super) fn sleep(&mut self, ctx: &mut GameContext) {
        if self.confirm_sleep(ctx, SleepChoice::Sleeper(10), 0.0) {
            return;
        }
        let before_fatigue = profile_of(ctx).fatigue;
        // Finishing a reset already under way sleeps only what is left of it,
        // which is not the full ten hours the badge asks for.
        let stays = self
            .driving
            .read(|d| d.trip.road_ahead_stays_in_canada())
            .unwrap_or(false);
        let night = hos_of(ctx).full_night(stays);
        let full_night = hos_of(ctx).reset_minutes_left(night).is_none();
        let Some(text) = self.driving.clone().with(ctx, |d, ctx| {
            let owed = hos_of(ctx).reset_minutes_left(night);
            let canadian_reset = night == FullNight::EightHours;
            let minutes = owed.unwrap_or(night.minutes());
            let (engine_off, bunk) = BunkSleep::sleep(d, ctx, minutes);
            settle_lift_before_sleep(d, ctx);
            let cycle_before = hos_of(ctx).cycle_used_min();
            hos_mut_of(ctx).rest_reset(night);
            let clocks = clocks_reset_text(
                &ctx.settings.hos_mode,
                hos_of(ctx).cycle_restarted_since(cycle_before),
            );
            // Sleep takes fatigue off by the hour, so a driver who went to
            // bed exhausted can wake with some left.
            let rested = {
                let p = profile_mut_of(ctx);
                let nominal = hos::rest_sleep(p.fatigue, minutes);
                p.fatigue = bunk.as_ref().map_or(nominal, |result| {
                    result.full_fatigue_after(p.fatigue, minutes)
                });
                Alertness::from_fatigue(p.fatigue) == Alertness::Rested
            };
            let slept = match (owed, rested, canadian_reset) {
                (Some(left), true, false) => format!(
                    "You slept {} more, 10 hours of rest in a row, and woke rested.",
                    hos::duration_text(left / 60.0)
                ),
                (Some(left), false, false) => format!(
                    "You slept {} more, 10 hours of rest in a row, and woke still tired.",
                    hos::duration_text(left / 60.0)
                ),
                (Some(left), true, true) => format!(
                    "You slept {} more, 8 hours of rest in a row, and woke rested.",
                    hos::duration_text(left / 60.0)
                ),
                (Some(left), false, true) => format!(
                    "You slept {} more, 8 hours of rest in a row, and woke still tired.",
                    hos::duration_text(left / 60.0)
                ),
                (None, true, false) => "You slept 10 hours and woke rested.".to_string(),
                (None, false, false) => "You slept 10 hours and woke still tired.".to_string(),
                (None, true, true) => "You slept 8 hours and woke rested.".to_string(),
                (None, false, true) => "You slept 8 hours and woke still tired.".to_string(),
            };
            // Said after the clocks when the night left the cycle used up.
            let clocks = format!("{clocks}{}", restart::still_used_up(ctx));
            let bunk_text = bunk
                .as_ref()
                .map_or_else(String::new, |result| result.wake_text(ctx));
            format!(
                "{engine_off}{slept} It is {}. {clocks} {}{bunk_text}{}",
                clock_text(d.trip.local_hour()),
                deadline_text(d, ctx),
                wake_air_instruction(d)
            )
        }) else {
            return;
        };
        self.save_here(ctx, true);
        ctx.audio.play("ui/notify");
        ctx.say(&text);
        // Five-by-Two is ten hours in the bunk: the 8-hour Canadian night
        // does not earn it (director, 2026-11-25).
        if full_night && night == FullNight::TenHours {
            ctx.award_achievement("slept_on_route");
        }
        if Alertness::from_fatigue(before_fatigue) < Alertness::Severe {
            ctx.award_achievement("sleep_before_exhaustion");
        }
        ctx.award_restart_badges(false);
        self.refresh(ctx, true);
    }
}
