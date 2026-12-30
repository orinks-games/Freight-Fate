//! Audio menu rows and their matching Left/Right actions.

use super::super::settings::LISTENING_PREVIEW_ROW;
use super::{
    adjust, back_row, cue_loudness_label, dyn_label, on_off, pct, radio_sound_name, row,
    touch_help, Adjust, Row, SettingsCategoryState, STREAMER_SAFE_HELP, STREAMER_SAFE_HELP_PHONE,
};
use crate::states::base::MenuItem;

impl SettingsCategoryState {
    pub(super) fn audio_adjust_actions(&self) -> Vec<Adjust> {
        let mut actions = vec![
            adjust(|s, ctx, d| s.volume(ctx, "master_volume", 0.1 * d as f64)),
            adjust(|s, ctx, d| s.volume(ctx, "sfx_volume", 0.1 * d as f64)),
            adjust(|s, ctx, d| s.cycle_listening_mode(ctx, d)),
            adjust(|_s, _ctx, _d| {}), // The test plays only on Choose.
            adjust(|s, ctx, d| s.cycle_cue_loudness(ctx, d)),
            adjust(|s, ctx, d| s.toggle_steering_guide_inverted(ctx, d)),
            adjust(|s, ctx, d| s.toggle_lane_guide_tone(ctx, d)),
            adjust(|s, ctx, d| s.volume(ctx, "weather_volume", 0.1 * d as f64)),
            adjust(|s, ctx, d| s.volume(ctx, "outside_volume", 0.1 * d as f64)),
            adjust(|s, ctx, d| s.cycle_trains(ctx, d)),
            adjust(|s, ctx, d| s.volume(ctx, "trains_volume", 0.1 * d as f64)),
            adjust(|s, ctx, d| s.volume(ctx, "road_noise_volume", 0.1 * d as f64)),
            adjust(|s, ctx, d| s.volume(ctx, "road_surface_volume", 0.1 * d as f64)),
            adjust(|s, ctx, d| s.volume(ctx, "engine_volume", 0.1 * d as f64)),
            adjust(|s, ctx, d| s.toggle_engine_voice(ctx, d)),
            adjust(|s, ctx, d| s.volume(ctx, "music_volume", 0.1 * d as f64)),
            adjust(|s, ctx, d| s.toggle_music_source(ctx, d)),
            adjust(|s, ctx, d| s.roll_music_seed(ctx, d)),
            adjust(|s, ctx, d| s.volume(ctx, "radio_volume", 0.1 * d as f64)),
            adjust(|s, ctx, d| s.toggle_radio_streamer_safe(ctx, d)),
        ];
        // Phones have no personal playlists to shuffle.
        if crate::device::personal_playlists() {
            actions.push(adjust(|s, ctx, d| s.toggle_radio_shuffle_playlists(ctx, d)));
        }
        actions.extend([
            adjust(|s, ctx, d| s.toggle_radio_cab_speakers(ctx, d)),
            // Radio stations: Enter opens the list of station
            // packs, so Left and Right leave it alone.
            adjust(|_s, _ctx, _d| {}),
            adjust(|s, ctx, d| s.toggle_duck_for_speech(ctx, d)),
            adjust(|s, ctx, d| s.volume(ctx, "ui_volume", 0.1 * d as f64)),
        ]);
        actions
    }

    pub(super) fn audio_items(&self) -> Vec<Row> {
        let mut rows = vec![
            row(
                dyn_label(|s| format!("Master volume: {} percent", pct(s.master_volume))),
                adjust(|s, ctx, d| s.volume(ctx, "master_volume", 0.1 * d as f64)),
                "Overall game volume.",
            ),
            row(
                dyn_label(|s| format!("Gameplay cues volume: {} percent", pct(s.sfx_volume))),
                adjust(|s, ctx, d| s.volume(ctx, "sfx_volume", 0.1 * d as f64)),
                "Horn, alerts, traffic, wipers, the cab fan, wind at the open window, facility and other gameplay cue sounds.",
            ),
            row(
                dyn_label(|s| format!("Listening mode: {}", s.listening_mode().label())),
                adjust(|s, ctx, d| s.cycle_listening_mode(ctx, d)),
                "Headphones is the default. Speakers uses a stereo mix for speakers. \
                 Mono plays the same game sound through both channels.",
            ),
                MenuItem::new(LISTENING_PREVIEW_ROW, |_s: &mut SettingsCategoryState, ctx| {
                ctx.preview_listening_mode();
            })
            .help(
                "Play one vehicle crossing from left to right in front of you, at your \
                 Gameplay cues volume. Mono keeps the vehicle centered.",
            ),
            touch_help::with_touch(row(
                dyn_label(|s| format!("Lane and edge cue volume: {}", cue_loudness_label(s))),
                adjust(|s, ctx, d| s.cycle_cue_loudness(ctx, d)),
                "How loud the lane and edge cues are next to everything \
                 else: the rumble strip, the gravel off the pavement, the lane \
                 locator on {{lane_locator}}, and the transverse strips before a \
                 dangerous bend. It adjusts only these cues, on top of Gameplay \
                 cues volume. Quieter sits under the engine, standard matches \
                 it, louder cuts through.",
            ), |_| touch_help::CUE_VOLUME.to_string()),
            row(
                dyn_label(|s| {
                    format!(
                        "Steering guide: {}",
                        if s.steering_guide_inverted {
                            "steer away from the engine"
                        } else {
                            "steer toward the engine"
                        }
                    )
                }),
                adjust(|s, ctx, d| s.toggle_steering_guide_inverted(ctx, d)),
                "Which way to steer when the engine sound moves to one side. \
                 Toward the engine is the default: the engine moves to the \
                 side you have to turn to, then back to the middle as you \
                 turn. Away from the engine flips it, for drivers used to \
                 that from audio racing games.",
            ),
            row(
                dyn_label(|s| {
                    format!(
                        "Lane guide sound: {}",
                        if s.lane_guide_tone { "tone" } else { "engine" }
                    )
                }),
                adjust(|s, ctx, d| s.toggle_lane_guide_tone(ctx, d)),
                "What leans toward the side to steer. The engine is the \
                 default: the engine sound moves toward the side you need \
                 and comes back to the middle once you are through. Tone plays a soft note instead, panned the same \
                 way, for setups where the engine is hard to place. A held \
                 note is tiring over a long haul.",
            ),
            row(
                dyn_label(|s| format!("Weather sounds volume: {} percent", pct(s.weather_volume))),
                adjust(|s, ctx, d| s.volume(ctx, "weather_volume", 0.1 * d as f64)),
                "Rain, wind, thunder, snow, and fog sounds.",
            ),
            row(
                dyn_label(|s| format!("Outside sounds volume: {} percent", pct(s.outside_volume))),
                adjust(|s, ctx, d| s.volume(ctx, "outside_volume", 0.1 * d as f64)),
                "Birds by day, insects at night, and the rivers you pass.",
            ),
            row(
                dyn_label(|s| format!("Trains: {}", trains_label(s.trains_mode()))),
                adjust(|s, ctx, d| s.cycle_trains(ctx, d)),
                "On: trains run on the tracks near your road, and one can stop you at a \
                 railroad crossing. Sounds only: you hear trains and they never stop you.",
            ),
            row(
                dyn_label(|s| format!("Trains volume: {} percent", pct(s.trains_volume))),
                adjust(|s, ctx, d| s.volume(ctx, "trains_volume", 0.1 * d as f64)),
                "Trains and crossing bells.",
            ),
            row(
                dyn_label(|s| format!("Road noise volume: {} percent", pct(s.road_noise_volume))),
                adjust(|s, ctx, d| s.volume(ctx, "road_noise_volume", 0.1 * d as f64)),
                "The steady sound of the tires on the road. It rises with speed.",
            ),
            row(
                dyn_label(|s| {
                    format!("Road surface volume: {} percent", pct(s.road_surface_volume))
                }),
                adjust(|s, ctx, d| s.volume(ctx, "road_surface_volume", 0.1 * d as f64)),
                "Tires on concrete, gravel and steel grates, and the thump of pavement seams and bridge joints.",
            ),
            row(
                dyn_label(|s| format!("Engine sounds volume: {} percent", pct(s.engine_volume))),
                adjust(|s, ctx, d| s.volume(ctx, "engine_volume", 0.1 * d as f64)),
                "Engine start, shutdown, and running engine sounds, with the turbo and the rear axle's whine.",
            ),
            row(
                dyn_label(|s| format!("Engine sound: {}", s.engine_voice_mode().label())),
                adjust(|s, ctx, d| s.toggle_engine_voice(ctx, d)),
                "Truck-specific matches the diesel to your truck. Recorded Mack uses stereo recordings \
                 from a Mack cab. Classic plays the original engine loop. Changes apply while driving.",
            ),
            row(
                dyn_label(|s| format!("Music volume: {} percent", pct(s.music_volume))),
                adjust(|s, ctx, d| s.volume(ctx, "music_volume", 0.1 * d as f64)),
                "Menu and facility background music volume.",
            ),
            row(
                dyn_label(|s| {
                    format!(
                        "Music source: {}",
                        if s.synth_music { "Synthesized" } else { "Original" }
                    )
                }),
                adjust(|s, ctx, d| s.toggle_music_source(ctx, d)),
                "Synthesized plays menu music and the Roadhouse station made by the \
                 game itself, with no AI-made songs or voices, and takes Freight \
                 Fate's other stations off the dial. Original plays the full \
                 soundtrack.",
            ),
            // Enter types a seed; Left and Right roll one (the adjust table).
            MenuItem::new(
                dyn_label(|s| format!("Music seed: {}", s.music_seed)),
                |_s: &mut SettingsCategoryState, ctx| {
                    ctx.push_state(SettingsCategoryState::music_seed_entry())
                },
            )
            .help(
                "Enter types a seed, a whole number. Left or Right rolls a new one. \
                 Every synthesized piece changes with it.",
            )
            .touch_help(touch_help::MUSIC_SEED),
            row(
                dyn_label(|s| format!("In-cab radio volume: {} percent", pct(s.radio_volume))),
                adjust(|s, ctx, d| s.volume(ctx, "radio_volume", 0.1 * d as f64)),
                "Radio volume while driving. Low by default so speech, engine, and safety cues stay clear.",
            ),
            row(
                dyn_label(|s| {
                    format!("Radio streamer-safe mode: {}", on_off(s.radio_streamer_safe))
                }),
                adjust(|s, ctx, d| s.toggle_radio_streamer_safe(ctx, d)),
                if crate::device::personal_playlists() {
                    STREAMER_SAFE_HELP
                } else {
                    STREAMER_SAFE_HELP_PHONE
                },
            ),
        ];
        // Phones have no personal playlists to shuffle.
        if crate::device::personal_playlists() {
            rows.push(row(
                dyn_label(|s| {
                    format!(
                        "Shuffle personal playlists: {}",
                        on_off(s.radio_shuffle_playlists)
                    )
                }),
                adjust(|s, ctx, d| s.toggle_radio_shuffle_playlists(ctx, d)),
                "On plays each of your playlists in a random order, every track \
                 once before any repeats. Off plays the file top to bottom.",
            ));
        }
        rows.extend([
            row(
                dyn_label(|s| {
                    let sound = radio_sound_name(s.radio_cab_speakers);
                    format!("Radio sound: {sound}")
                }),
                adjust(|s, ctx, d| s.toggle_radio_cab_speakers(ctx, d)),
                "Cab speakers plays the radio through the truck's door \
                 speakers in the small cab, and lowering the driver window \
                 brightens it. Clean plays it exactly as the station sends it.",
            ),
            Self::radio_stations_row(),
            row(
                dyn_label(|s| {
                    format!(
                        "Lower game sounds during speech: {}",
                        on_off(s.duck_audio_for_speech)
                    )
                }),
                adjust(|s, ctx, d| s.toggle_duck_for_speech(ctx, d)),
                "While the road voice speaks, the engine, weather, outside \
                 sounds, and radio drop to half volume, then come back.",
            ),
            row(
                dyn_label(|s| format!("Menu and UI sounds volume: {} percent", pct(s.ui_volume))),
                adjust(|s, ctx, d| s.volume(ctx, "ui_volume", 0.1 * d as f64)),
                "Menu movement, selection, warning, and cash sounds.",
            ),
        ]);
        rows.push(back_row());
        rows
    }
}

/// The "Trains" setting's spoken value.
pub(super) fn trains_label(mode: ff_core::sim::trains::sim::TrainsMode) -> &'static str {
    use ff_core::sim::trains::sim::TrainsMode;
    match mode {
        TrainsMode::On => "On",
        TrainsMode::SoundsOnly => "Sounds only",
        TrainsMode::Off => "Off",
    }
}
