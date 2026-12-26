//! Spoken forecast for a rest-stop sleep choice. This simulates the ELD on a
//! clone so a preview cannot change the driver's clock, deadline, or fatigue.

use ff_core::pyfmt::fmt_f;
use ff_core::sim::hos::{self, RestartOffer, RestartPlace};

use crate::app::GameContext;
use crate::states::driving::DrivingState;
use crate::states::driving_core::{
    clock_text, full_night_of, profile_of, DRIVE_PHASE_PICKUP, MOTEL_COST,
};

use super::bunk_sleep::BunkSleep;

/// Said in a sleep's forecast when live cattle would pass the 28-hour limit
/// before the driver wakes.
pub const CATTLE_LIMIT_IN_SLEEP_TEXT: &str = "The cattle pass the 28-hour limit while you sleep.";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SleepChoice {
    Sleeper(i64),
    Lot,
    Motel,
    /// The cycle restart, in the sleeper berth, the lot or a motel room.
    Restart(RestartPlace),
}

impl SleepChoice {
    /// Hours this choice sleeps; a full reset sleeps the hours the rules in
    /// force reset on (`reset_hours`: 10, or 8 in Canada).
    fn hours(self, reset_hours: i64) -> i64 {
        match self {
            Self::Sleeper(10) | Self::Lot | Self::Motel => reset_hours,
            Self::Sleeper(hours) => hours,
            // The restart's minutes come from its offer, never from here.
            Self::Restart(_) => 0,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Sleeper(_) | Self::Restart(RestartPlace::Sleeper | RestartPlace::Terminal) => {
                "sleeper berth"
            }
            Self::Lot | Self::Restart(RestartPlace::Lot) => "the lot",
            Self::Motel | Self::Restart(RestartPlace::Motel) => "a motel room",
        }
    }
}

pub(super) fn sleep_preview(d: &DrivingState, ctx: &GameContext, choice: SleepChoice) -> String {
    let profile = profile_of(ctx);
    let night = full_night_of(ctx, d);
    // The reset row sleeps only what is left of a rest already under way, so
    // the forecast uses the same minutes the sleep will spend.
    let owed = match choice {
        SleepChoice::Sleeper(10) => profile.hos.reset_minutes_left(night),
        _ => None,
    };
    // The restart rests what is left of it, the same minutes the pick takes.
    let restart = match choice {
        SleepChoice::Restart(_) => Some(profile.hos.restart_offer(&ctx.settings.hos_mode)),
        _ => None,
    };
    let reset_hours = night.hours();
    let minutes = match restart {
        Some(offer) => offer.minutes(),
        None => owed.unwrap_or(choice.hours(reset_hours) as f64 * 60.0),
    };
    let span = hos::duration_text(minutes / 60.0);
    let more = if owed.is_some() || matches!(restart, Some(RestartOffer::Finish { .. })) {
        " more"
    } else {
        ""
    };
    let mut after = profile.hos.clone();
    let completed_split = match choice {
        SleepChoice::Sleeper(10) | SleepChoice::Lot | SleepChoice::Motel => {
            after.rest_reset(night);
            false
        }
        SleepChoice::Restart(place) => {
            after.finish_restart(place.duty_status());
            false
        }
        SleepChoice::Sleeper(_) => after.sleeper_split_rest(minutes),
    };
    // An 8-hour Canadian night ends the Canadian counts without the US
    // full_reset record, and is a full night all the same.
    let full_reset = matches!(choice, SleepChoice::Sleeper(10) | SleepChoice::Restart(_))
        || after
            .history
            .last()
            .is_some_and(|event| event.source == "full_reset");
    // A coffee or drink that wears off during the sleep is paid back first,
    // as the sleep itself does it.
    let wake_h = d.absolute_game_hour(ctx, None) + minutes / 60.0;
    let lying_down = (profile.fatigue + profile.stimulant_loan().owed_by(wake_h)).min(100.0);
    let nominal_fatigue_after = match choice {
        SleepChoice::Restart(RestartPlace::Lot) => hos::rest_poor_sleep(lying_down, minutes),
        SleepChoice::Restart(_) => hos::rest_sleep(lying_down, minutes),
        SleepChoice::Sleeper(_) if full_reset => hos::rest_sleep(lying_down, minutes),
        SleepChoice::Motel => hos::rest_sleep(lying_down, minutes),
        SleepChoice::Lot => hos::rest_poor_sleep(lying_down, minutes),
        SleepChoice::Sleeper(_) => hos::rest_sleeper_split(lying_down, minutes, completed_split),
    };
    let bunk = if matches!(
        choice,
        SleepChoice::Sleeper(_) | SleepChoice::Restart(RestartPlace::Sleeper)
    ) {
        BunkSleep::preview(d, minutes)
    } else {
        None
    };
    let fatigue_after = bunk.as_ref().map_or(nominal_fatigue_after, |result| {
        if full_reset {
            result.full_fatigue_after(lying_down, minutes)
        } else {
            result.split_fatigue_after(lying_down, nominal_fatigue_after)
        }
    });
    let bunk_text = bunk
        .as_ref()
        .map_or_else(String::new, |result| result.preview_text(ctx));
    let enforces_window = hos::enforces_shift_window(&ctx.settings.hos_mode);
    let full_sleep_line = if !enforces_window {
        if reset_hours == 8 {
            "A full 8-hour sleep resets your driving hours."
        } else {
            "A full 10-hour sleep resets your driving hours."
        }
    } else if reset_hours == 8 {
        "A full 8-hour sleep resets your driving hours and your work day."
    } else {
        "A full 10-hour sleep resets your driving hours and your work day."
    };
    let restart_effect = restart.map(RestartOffer::effect_text);
    let effect = match choice {
        SleepChoice::Restart(_) => restart_effect.as_deref().unwrap_or(full_sleep_line),
        SleepChoice::Lot | SleepChoice::Motel => full_sleep_line,
        SleepChoice::Sleeper(_) if full_reset => full_sleep_line,
        SleepChoice::Sleeper(_) if completed_split => {
            "This finishes a split rest, and both parts count."
        }
        SleepChoice::Sleeper(7 | 8) => {
            if enforces_window {
                "Your work day pauses while you sleep. This rest alone does not restore driving time. Pairing the split can."
            } else {
                "This rest alone does not restore driving time. Pairing the split can."
            }
        }
        SleepChoice::Sleeper(_) => {
            if enforces_window {
                "This sleep alone does not restore driving time. Your work day keeps counting until the split is paired."
            } else {
                "This sleep alone does not restore driving time until the split is paired."
            }
        }
    };
    let wake_hour = d.trip.local_hour() + minutes / 60.0;
    let legal = match after.drive_and_window_left_min(&ctx.settings.hos_mode) {
        Some((drive_left, duty_left)) => {
            let drive_left = drive_left / 60.0;
            if !enforces_window || !duty_left.is_finite() {
                format!(
                    "Afterward, {} of driving left.",
                    hos::hours_text(drive_left * 60.0)
                )
            } else {
                let duty_left = duty_left / 60.0;
                if duty_left <= 0.0 {
                    format!(
                        "Afterward, {} of driving left, but your work day is over.",
                        hos::hours_text(drive_left * 60.0)
                    )
                } else {
                    let cutoff = clock_text((wake_hour + duty_left) % 24.0);
                    format!(
                        "Afterward, {} of driving left. Your work day ends in {} at {cutoff}.",
                        hos::hours_text(drive_left * 60.0),
                        hos::hours_text(duty_left * 60.0)
                    )
                }
            }
        }
        None => hos::HOURS_OFF.to_string(),
    };
    let deadline = if d.job.personal_road_trip {
        "Personal road trip, no deadline.".to_string()
    } else if d.phase == DRIVE_PHASE_PICKUP {
        format!(
            "Delivery deadline starts after loading, {} hours to deliver.",
            fmt_f(d.job.deadline_game_h, 1)
        )
    } else {
        let deadline_left = d.job.deadline_game_h - (d.trip.game_minutes + minutes) / 60.0;
        if deadline_left > 0.0 {
            format!(
                "The delivery deadline will be in {} hours.",
                fmt_f(deadline_left, 1)
            )
        } else if deadline_left < 0.0 {
            format!(
                "You will be {} hours past the delivery deadline.",
                fmt_f(-deadline_left, 1)
            )
        } else {
            "The delivery deadline will have arrived.".to_string()
        }
    };
    // A sleep that carries live cattle past their 28-hour limit costs the
    // load every hour past it; the forecast is the last place to hear it.
    let cattle = d
        .livestock()
        .filter(|load| load.aboard())
        .map(|load| load.limit_left_min())
        .filter(|left| *left > 0.0 && *left <= minutes)
        .map(|_| format!(" {CATTLE_LIMIT_IN_SLEEP_TEXT}"))
        .unwrap_or_default();
    let pending = after
        .split_pending_spoken()
        .map(|summary| format!(" {summary}"))
        .unwrap_or_default();
    let room = match (choice, restart) {
        (SleepChoice::Motel, _) => Some(MOTEL_COST),
        (SleepChoice::Restart(RestartPlace::Motel), Some(offer)) => Some(offer.motel_cost()),
        _ => None,
    };
    let cost = room
        .map(|dollars| format!(" The room costs {} dollars.", fmt_f(dollars, 0)))
        .unwrap_or_default();
    if restart.is_some() {
        return format!(
            "Rest {span}{more} at {}. {effect} {legal} Fatigue {} to {}. Clock moves ahead \
             {span}. {deadline}{cattle}{cost}{bunk_text} Select again to rest.",
            choice.name(),
            fmt_f(profile.fatigue, 0),
            fmt_f(fatigue_after, 0)
        );
    }
    format!(
        "Sleep {span}{more} at {}. {effect} {legal} Fatigue {} to {}. Clock moves ahead {span}. \
         {deadline}{cattle}{pending}{cost}{bunk_text} Select again to sleep.",
        choice.name(),
        fmt_f(profile.fatigue, 0),
        fmt_f(fatigue_after, 0)
    )
}
