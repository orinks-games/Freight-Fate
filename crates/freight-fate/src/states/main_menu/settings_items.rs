//! The rows of every settings category, and the Left/Right action table
//! that mirrors them (`SettingsCategoryState.build_items`, `_adjust`,
//! `_speech_control_specs`, `_driving_assist_specs` in `main_menu.py`).

mod controls;
pub(super) use controls::{row_key, ControlsHardware};
mod dynamic;
mod radio_stations;
mod touch_help;
mod voice_groups;

use std::rc::Rc;

use ff_core::pyfmt::round_py_int;
use ff_core::settings::Settings;
use ff_core::units::UnitsMode;

use super::settings::{Adjust, SettingsCategoryState};
use super::settings_actions::{
    acc_gap_label, assist_preset_label, backup_announcements_label, cue_loudness_label,
    descent_level_label, driving_physics_label, hos_label, lane_keeping_label, language_label,
    output_label, pace_label, road_hazards_label, score_display_label, update_channel,
};
use super::speech_voices::{
    event_voice_help, event_voice_label, main_voice_label, speech_voice_label,
};
use crate::app::GameContext;
use crate::states::base::{Label, Menu, MenuItem};
use crate::states::main_menu_help::render_help_line;
use crate::states::update::UpdateCheckState;

type Row = MenuItem<SettingsCategoryState>;

/// One Speech-category control: a label, the Left/Right action, its help.
pub(super) struct SpeechSpec {
    pub label: Label<SettingsCategoryState>,
    pub action: Adjust,
    pub help: &'static str,
}

fn on_off(flag: bool) -> &'static str {
    if flag {
        "on"
    } else {
        "off"
    }
}

/// The Radio sound row's value. Each is a whole literal so a catalog can
/// translate it.
fn radio_sound_name(cab_speakers: bool) -> &'static str {
    if cab_speakers {
        "Cab speakers"
    } else {
        "Clean"
    }
}

fn pct(level: f64) -> i64 {
    round_py_int(level * 100.0)
}

fn pan_label(pan: f64) -> String {
    let p = round_py_int(pan.clamp(-1.0, 1.0) * 100.0);
    if p == 0 {
        "Center".to_string()
    } else if p < 0 {
        format!("{} percent left", -p)
    } else {
        format!("{} percent right", p)
    }
}

fn dyn_label(f: impl Fn(&Settings) -> String + 'static) -> Label<SettingsCategoryState> {
    Label::dynamic(move |_s, ctx| f(&ctx.settings))
}

fn adjust(f: impl Fn(&mut SettingsCategoryState, &mut GameContext, i64) + 'static) -> Adjust {
    Rc::new(f)
}

/// Help for the streamer-safe row. Phones have no personal playlists, and
/// tune by gesture rather than with station keys
/// ([`STREAMER_SAFE_HELP_PHONE`]).
const STREAMER_SAFE_HELP: &str = "Off plays the full dial, including real public streams and \
     personal playlists. On keeps the radio to built-in safe \
     stations, for streaming or recording. With Music source set to \
     Synthesized, On keeps the radio on the Roadhouse and station \
     keys do nothing.";
const STREAMER_SAFE_HELP_PHONE: &str =
    "Off plays the full dial, including real public streams. On \
     keeps the radio to built-in safe stations, for streaming or recording. With Music source \
     set to Synthesized, On keeps the radio on the Roadhouse and tuning does nothing.";

const DRIVING_HINTS_HELP: &str = "On, driving lines name the key for the next step, like \
     Press X to signal for the exit. Off, they leave the key \
     out. Driving school always names it.";

const CHATTER_HELP: &str = "Extra callouts between directions: parks, rivers, mountain \
     passes, museums and billboards. Right arrow turns all \
     on, Left arrow all off, and the switches below pick each \
     kind. Safety and navigation are never affected. Town \
     names are the Place callouts row below.";

/// The touch help of a Speech row whose help names keys.
fn speech_touch_help(help: &str) -> Option<&'static str> {
    if help == DRIVING_HINTS_HELP {
        Some(touch_help::DRIVING_HINTS)
    } else if help == CHATTER_HELP {
        Some(touch_help::CHATTER)
    } else {
        None
    }
}

/// A settings row. Its help may name a control as `{{id}}`, read in the
/// player's own keys the way the help pages read them.
fn row(label: Label<SettingsCategoryState>, action: Adjust, help: &str) -> Row {
    let help = help.to_string();
    row_dyn_help(label, action, move |_| help.clone())
}

/// A row whose help reads the settings as they stand, for help that has to
/// describe what another row has set.
fn row_dyn_help(
    label: Label<SettingsCategoryState>,
    action: Adjust,
    help: impl Fn(&Settings) -> String + 'static,
) -> Row {
    MenuItem::new(label, move |s: &mut SettingsCategoryState, ctx| {
        action(s, ctx, 1)
    })
    .help(Label::dynamic(move |_s, ctx| {
        render_help_line(ctx, &help(&ctx.settings))
    }))
}

/// What leans and which way to steer, as the Steering guide and Lane guide
/// sound rows under Audio have it set.
fn steering_lean_text(s: &Settings) -> String {
    let what = if s.lane_guide_tone {
        "a soft tone leans"
    } else {
        "the engine leans"
    };
    let way = if s.steering_guide_inverted {
        "away from"
    } else {
        "toward"
    };
    format!("{what} {way} where the wheel should go, so steer {way} it")
}

fn back_row() -> Row {
    MenuItem::new("Back", |s: &mut SettingsCategoryState, ctx| s.go_back(ctx))
}

/// `(field, label, help)` for each driving assist row.
pub(super) const DRIVING_ASSIST_SPECS: [(&str, &str, &str); 15] = [
    (
        "automatic_emergency_braking",
        "Automatic emergency braking",
        "After a hazard warning, the truck brakes itself if you have not slowed enough.",
    ),
    (
        "lane_departure_warning",
        "Lane-departure warning",
        "A spoken and sounded warning when the truck drifts toward a lane edge.",
    ),
    (
        "stop_and_go_assist",
        "Stop-and-go assistance",
        "Cruise slows behind traffic and resumes when it is safe.",
    ),
    (
        "descent_speed_control",
        "Descent speed control",
        "With cruise on, holds a steep downhill grade at the speed your truck and load can take. It uses the engine brake and short brake applications. On Standard and Strong, braking sets a new, lower speed to hold. Strong also brakes sooner to hold that speed.",
    ),
    (
        "exit_speed_assist",
        "Exit speed assistance",
        "After you signal for an exit, it slows the truck if it is too fast to reach the exit lane. It keeps the approach within 10 miles per hour of road speed and brakes in the exit lane to the exit speed. You still take the exit.",
    ),
    (
        "destination_approach_assist",
        "Facility stopping assistance",
        "On the last stretch to a facility, rest stop or open weigh station, it works the throttle and brakes: up to 12 miles per hour, a slow creep for the last 200 feet, then a stop. It never picks an exit, enters a yard or docks. In a chain-law area it also stops to put chains on, about 30 minutes, and to take them off, about 10. It never buys chains. Realistic leaves it off. Balanced and All assists turn it on.",
    ),
    (
        "curve_speed_assist",
        "Curve assistance",
        "Takes mapped bends and street corners for you. It slows to the advised speed on the service brakes, adding the engine brake only on a steep downgrade, and steers through. While it steers, the engine sound moves to one side only when you drift. Lane keeping is a separate setting and keeps you between the lines the rest of the time.",
    ),
    (
        "route_transition_assist",
        "Ramp assistance",
        "On an exit ramp, holds the truck to the ramp's speed and stops it for the light, stop sign, yield or roundabout at the end.",
    ),
    (
        "auto_wipers",
        "Automatic wipers",
        "Matches wiper speed to rain and snow and turns wipers off when dry. On in All assists, off in Balanced and Realistic.",
    ),
    (
        "auto_climate",
        "Automatic climate",
        "Engages heat and fan speed to clear and prevent windshield frost and fog. On in All assists, off in Balanced and Realistic.",
    ),
    // The speed keeper is an input-accessibility aid, not a driving
    // assist -- it lives in Gameplay, Controls, and there is exactly one
    // row for it. It used to appear here too, a second live control for
    // the one setting, which is a real hazard in a spoken list.
    (
        "pedal_latch",
        "Latching brake",
        "With Toggle pedals off, tap the brake, then press it again and hold half a second. A click means the brake now holds by itself. One press of {{brake}} releases it, and so does the accelerator. Presets never change this.",
    ),
    (
        "toggle_pedals",
        "Toggle pedals",
        "Press and release gas or brake to keep it on. Press it again to let it go, or press the other pedal to switch. On a controller, a full pull of the brake trigger is the emergency brake. To change direction, stop and choose Reverse or Shift up in Driving commands, Gears and engine brake. This replaces Latching brake while on.",
    ),
    (
        "predictive_cruise",
        "Predictive cruise",
        "Cruise reads the road a mile and a half ahead: a little extra speed before a climb, easing at a crest, no speed added before a descent. Presets never change this.",
    ),
    (
        "curve_callouts",
        "Curve callouts",
        "Bends that demand slowing are called before they arrive, like Sharp left, half a mile, advise 35. Bends you are already slow enough for stay silent. Press {{upcoming}} to list the next few either way. Presets never change this.",
    ),
    // The speed keeper holds a speed for you, so it belongs with the
    // rest of the driving help rather than in Controls, where it sat
    // among the keyboard, controller and units rows. Like the other
    // input-accessibility aids above it, presets never touch it.
    (
        "speed_keeper",
        "Low-speed cruise",
        "In low-speed zones, like facility roads, gates, and construction zones, {{cruise}} holds your current speed, then hands back to normal cruise on open roads. It eases off early for the next turn or the next lower limit. Braking cancels it. Presets never change this.",
    ),
];

/// `getattr(s, field)` for the boolean assist rows.
pub(super) fn assist_flag(s: &Settings, field: &str) -> bool {
    match field {
        "automatic_emergency_braking" => s.automatic_emergency_braking,
        "lane_departure_warning" => s.lane_departure_warning,
        "stop_and_go_assist" => s.stop_and_go_assist,
        "exit_speed_assist" => s.exit_speed_assist,
        "destination_approach_assist" => s.destination_approach_assist,
        "curve_speed_assist" => s.curve_speed_assist,
        "route_transition_assist" => s.route_transition_assist,
        "auto_wipers" => s.auto_wipers,
        "auto_climate" => s.auto_climate,
        "predictive_cruise" => s.predictive_cruise,
        "curve_callouts" => s.curve_callouts,
        "speed_keeper" => s.speed_keeper,
        "toggle_pedals" => s.toggle_pedals,
        _ => false,
    }
}

fn assist_value_text(s: &Settings, field: &str) -> String {
    match field {
        "descent_speed_control" => descent_level_label(s),
        "pedal_latch" => s.pedal_latch.clone(),
        _ => on_off(assist_flag(s, field)).to_string(),
    }
}

impl SettingsCategoryState {
    /// Speech-category controls as (label, action, help) triples.
    ///
    /// Built dynamically so the menu and the left/right adjust handler stay
    /// in sync, and so rate, pitch, volume, and voice only appear when the
    /// active voices actually support them (a running screen reader does
    /// not).
    pub(super) fn speech_control_specs(&self, ctx: &GameContext) -> Vec<SpeechSpec> {
        let speech = &ctx.speech;
        let mut specs = vec![
            SpeechSpec {
                label: dyn_label(|s| format!("Language: {}", language_label(s))),
                action: adjust(|s, ctx, d| s.cycle_language(ctx, d)),
                help: "Automatic follows your system language. Radio and \
                       recorded voices stay in English.",
            },
            SpeechSpec {
                label: dyn_label(|s| format!("Score display: {}", score_display_label(s))),
                action: adjust(|s, ctx, d| s.cycle_score_display(ctx, d)),
                help: "Choose whether reputation and dispatch trust read both their descriptive band and score, only the score, or only the description. Dispatch trust gives the reputation number only when reputation is what sets it. When debt, your CDL or your record sets it, you hear the reason instead.",
            },
            SpeechSpec {
                label: dyn_label(|s| {
                    format!("Driving speech: {}", s.driving_speech.replace('_', " "))
                }),
                action: adjust(|s, ctx, d| s.cycle_driving_speech(ctx, d)),
                help: "How much the road tells you. Standard speaks every \
                       confirmation, status update and traffic call, and a \
                       driving tip once per leg. Quiet speaks short \
                       confirmations, lane openings, and status updates, but \
                       not the traffic around you or tips. Urgent only keeps \
                       safety warnings and directions requiring action. Lines \
                       a setting leaves out make no sound and do not appear \
                       in message review. Readout keys always answer. \
                       Billboards, place names, and \
                       landmarks have their own switches below.",
            },
            SpeechSpec {
                label: dyn_label(|s| format!("Driving hints: {}", on_off(s.driving_hints))),
                action: adjust(|s, ctx, d| s.toggle_driving_hints(ctx, d)),
                help: DRIVING_HINTS_HELP,
            },
            SpeechSpec {
                label: dyn_label(|s| format!("Roadside chatter: {}", s.chatter_summary())),
                action: adjust(|s, ctx, d| s.set_all_chatter(ctx, d)),
                help: CHATTER_HELP,
            },
            SpeechSpec {
                label: dyn_label(|s| {
                    format!("Speak parks and forests: {}", on_off(s.chatter_parks))
                }),
                action: adjust(|s, ctx, _d| s.toggle_chatter(ctx, "chatter_parks")),
                help: "Callouts entering a national park, national forest, or \
                       other protected public land.",
            },
            SpeechSpec {
                label: dyn_label(|s| {
                    format!("Speak rivers and bridges: {}", on_off(s.chatter_rivers))
                }),
                action: adjust(|s, ctx, _d| s.toggle_chatter(ctx, "chatter_rivers")),
                help: "Callouts crossing a named river, lake or bay, or a big bridge.",
            },
            SpeechSpec {
                label: dyn_label(|s| {
                    format!("Speak mountain passes: {}", on_off(s.chatter_passes))
                }),
                action: adjust(|s, ctx, _d| s.toggle_chatter(ctx, "chatter_passes")),
                help: "Callouts approaching a named mountain pass, and famous \
                       highway markers like the Loneliest Road in America.",
            },
            SpeechSpec {
                label: dyn_label(|s| {
                    format!(
                        "Speak museums and attractions: {}",
                        on_off(s.chatter_museums)
                    )
                }),
                action: adjust(|s, ctx, _d| s.toggle_chatter(ctx, "chatter_museums")),
                help: "Callouts for museums and roadside attractions near the route.",
            },
            SpeechSpec {
                label: dyn_label(|s| format!("Speak billboards: {}", on_off(s.chatter_billboards))),
                action: adjust(|s, ctx, _d| s.toggle_chatter(ctx, "chatter_billboards")),
                help: "Roadside billboards, read as you pass them: attorney ads \
                       and questionable tourist traps.",
            },
            SpeechSpec {
                label: dyn_label(|s| format!("Place callouts: {}", s.place_callouts)),
                action: adjust(|s, ctx, d| s.cycle_place_callouts(ctx, d)),
                help: "Place names along the road. Sparse speaks only the towns \
                       with a speed limit of their own, like Entering \
                       Strawberry. All adds the towns the route passes. Off \
                       silences place names. Speed limits are never affected.",
            },
            SpeechSpec {
                label: dyn_label(|s| {
                    format!(
                        "Menu position announcements: {}",
                        on_off(s.announce_menu_position)
                    )
                }),
                action: adjust(|s, ctx, d| s.toggle_menu_position(ctx, d)),
                help: "On, menus say the position, like 3 of 10, after each option. \
                       Off, only the option.",
            },
            SpeechSpec {
                label: dyn_label(|s| {
                    format!(
                        "Say when a career is backed up: {}",
                        backup_announcements_label(s)
                    )
                }),
                action: adjust(|s, ctx, d| s.cycle_backup_announcements(ctx, d)),
                help: "How often you hear that a career is backed up to your \
                       orinks.net account. Every time, after each save. Once a \
                       session, the first backup of each career after the game \
                       starts. Never keeps it quiet. Backups keep going either \
                       way, and a refused backup is always spoken.",
            },
        ];
        // Android always speaks through its text to speech voice: the game's
        // gestures need TalkBack paused, and a paused TalkBack says nothing,
        // so there is no other main voice to offer.
        if !cfg!(target_os = "android") {
            specs.push(SpeechSpec {
                label: Label::dynamic(|_s, ctx| {
                    let options = ctx.speech.main_backend_options();
                    format!(
                        "Main voice: {}",
                        main_voice_label(&ctx.settings.main_backend, &options)
                    )
                }),
                action: adjust(|s, ctx, d| s.cycle_main_voice(ctx, d)),
                help: "The voice that reads menus and readouts. Automatic uses \
                       your screen reader when one is running, and a system \
                       voice when none is. A screen reader is listed only while \
                       it is running.",
            });
        }
        specs.push(SpeechSpec {
            label: Label::dynamic(|_s, ctx| {
                let main_name = ctx.speech.backend_name();
                let options = ctx.speech.event_backend_options();
                format!(
                    "Driving event voice: {}",
                    event_voice_label(&ctx.settings, &main_name, &options)
                )
            }),
            action: adjust(|s, ctx, d| s.cycle_event_voice(ctx, d)),
            help: event_voice_help(),
        });
        if speech.event_supports_pan() {
            specs.push(SpeechSpec {
                label: dyn_label(|s| {
                    format!("Driving voice pan: {}", pan_label(s.event_speech_pan))
                }),
                action: adjust(|s, ctx, d| s.adjust_event_pan(ctx, 0.1 * d as f64)),
                help: "Where the driving event voice sits in stereo, from 100 percent left \
                       through center to 100 percent right. Applies to driving announcements \
                       when the driving voice supports stereo panning.",
            });
        }
        // Braille only needs NVDA or JAWS, which phones and tablets do not
        // have.
        if !crate::device::phone() {
            specs.push(SpeechSpec {
                label: dyn_label(|s| format!("Output: {}", output_label(s))),
                action: adjust(|s, ctx, d| s.toggle_braille_only(ctx, d)),
                help: "Speech and braille speaks every line and, with NVDA or JAWS, \
                       shows it on your braille display too. Braille only puts \
                       every line on the display and speaks nothing: menus, \
                       readouts, and road events alike. Braille only needs NVDA or \
                       JAWS. With any other voice, the game keeps speaking.",
            });
        }
        if speech.backend_name().eq_ignore_ascii_case("jaws") {
            specs.push(SpeechSpec {
                label: Label::dynamic(|_s, ctx| {
                    let state = if ctx.services.jaws_script.installed() {
                        "faster"
                    } else {
                        "default"
                    };
                    format!("JAWS arrow keys: {state}")
                }),
                action: adjust(|s, ctx, d| s.toggle_jaws_arrow_script(ctx, d)),
                help: "JAWS reads each arrow key with its own script, which waits for \
                       the screen to change, so menus answer slowly and held arrows \
                       lag. Faster adds a small script for this game to your JAWS \
                       settings so the arrows answer at once. Default removes it. \
                       Restart JAWS if nothing changes.",
            });
        }
        if speech.supports_rate() {
            specs.push(SpeechSpec {
                label: dyn_label(|s| format!("Speech rate: {} percent", pct(s.speech_rate))),
                action: adjust(|s, ctx, d| s.adjust_speech(ctx, "speech_rate", 0.1 * d as f64)),
                help: "How fast the game's voice speaks.",
            });
        }
        if speech.supports_pitch() {
            specs.push(SpeechSpec {
                label: dyn_label(|s| format!("Speech pitch: {} percent", pct(s.speech_pitch))),
                action: adjust(|s, ctx, d| s.adjust_speech(ctx, "speech_pitch", 0.1 * d as f64)),
                help: "How high or low the game's voice sounds.",
            });
        }
        if speech.supports_volume() {
            specs.push(SpeechSpec {
                label: dyn_label(|s| format!("Speech volume: {} percent", pct(s.speech_volume))),
                action: adjust(|s, ctx, d| s.adjust_speech(ctx, "speech_volume", 0.1 * d as f64)),
                help: "Loudness of the game's voice, separate from sound volume.",
            });
        }
        let voices = speech.voice_names();
        // Android lists every engine's voices; there they are browsed by
        // engine and language first.
        if cfg!(target_os = "android") && voice_groups::grouped(&voices) {
            specs.extend(voice_groups::specs());
        } else if !voices.is_empty() {
            specs.push(SpeechSpec {
                label: Label::dynamic(|_s, ctx| {
                    let voices = ctx.speech.voice_names();
                    let voice = speech_voice_label(&ctx.settings.speech_voice, &voices);
                    format!("Speech voice: {voice}")
                }),
                action: adjust(|s, ctx, d| s.cycle_voice(ctx, d)),
                help: "Which installed voice the game speaks with.",
            });
        }
        // Weather, traffic, and parking sources, and the live-weather calendar,
        // used to live here. They are world simulation, not speech, so they
        // moved to Gameplay, World and traffic.
        specs
    }

    /// The Left/Right action for each row, in row order (`_adjust`'s table).
    pub(super) fn adjust_actions(&self, ctx: &GameContext) -> Vec<Adjust> {
        match self.category.as_str() {
            "speech" => self
                .speech_control_specs(ctx)
                .into_iter()
                .map(|spec| spec.action)
                .collect(),
            "difficulty" => vec![
                adjust(|s, ctx, d| s.cycle_pace(ctx, d)),
                adjust(|s, ctx, d| s.cycle_driving_physics(ctx, d)),
                adjust(|s, ctx, d| s.cycle_hos(ctx, d)),
                adjust(|s, ctx, d| s.cycle_road_hazards(ctx, d)),
                adjust(|s, ctx, d| s.toggle_hos_planning_hints(ctx, d)),
            ],
            "world" => vec![
                adjust(|s, ctx, d| s.toggle_real_weather(ctx, d)),
                adjust(|s, ctx, d| s.toggle_real_traffic(ctx, d)),
                adjust(|s, ctx, d| s.toggle_real_fuel_prices(ctx, d)),
                adjust(|s, ctx, d| s.toggle_real_parking(ctx, d)),
                adjust(|s, ctx, d| s.toggle_live_weather_calendar(ctx, d)),
                adjust(|s, ctx, d| s.toggle_facility_streets(ctx, d)),
            ],
            // A row with no value to step (a screen it opens) does nothing.
            "controls" => self
                .controls_rows(ctx)
                .into_iter()
                .map(|(_, action)| action.unwrap_or_else(|| adjust(|_s, _ctx, _d| {})))
                .collect(),
            "assistance" => {
                let mut actions = vec![
                    adjust(|s, ctx, d| s.cycle_assist_preset(ctx, d)),
                    adjust(|s, ctx, d| s.cycle_steering_assist(ctx, d)),
                    adjust(|s, ctx, d| s.cycle_speed_assist(ctx, d)),
                ];
                for (field, _, _) in DRIVING_ASSIST_SPECS {
                    actions.push(adjust(move |s, ctx, d| {
                        s.toggle_driving_assist(ctx, field, d)
                    }));
                }
                // The last row of this category was left out of the
                // arrow-key path, so Left and Right did nothing on it
                // while every other row answered. Every row added here
                // after Lane keeping must be appended below it, in the
                // same order build_items appends them.
                actions.push(adjust(|s, ctx, d| s.cycle_lane_keeping(ctx, d)));
                actions.push(adjust(|s, ctx, d| s.cycle_acc_gap(ctx, d)));
                actions
            }
            "audio" => {
                let mut actions = vec![
                    adjust(|s, ctx, d| s.volume(ctx, "master_volume", 0.1 * d as f64)),
                    adjust(|s, ctx, d| s.volume(ctx, "sfx_volume", 0.1 * d as f64)),
                    adjust(|s, ctx, d| s.cycle_cue_loudness(ctx, d)),
                    adjust(|s, ctx, d| s.toggle_steering_guide_inverted(ctx, d)),
                    adjust(|s, ctx, d| s.toggle_lane_guide_tone(ctx, d)),
                    adjust(|s, ctx, d| s.volume(ctx, "weather_volume", 0.1 * d as f64)),
                    adjust(|s, ctx, d| s.volume(ctx, "outside_volume", 0.1 * d as f64)),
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
            "updates" => {
                let mut actions = vec![
                    adjust(|s, ctx, d| s.toggle_update_channel(ctx, d)),
                    adjust(|s, ctx, d| s.toggle_update_mirror(ctx, d)),
                ];
                if ctx.settings.update_mirror_enabled {
                    actions.push(adjust(|_s, _ctx, _d| {}));
                }
                actions
            }
            // Reading the log's location is an action, not a value to
            // step through, so left/right does nothing on that row.
            "reports" => vec![
                adjust(|s, ctx, d| s.toggle_crash_report_offer(ctx, d)),
                adjust(|_s, _ctx, _d| {}),
            ],
            _ => Vec::new(),
        }
    }

    /// `build_items` for this category.
    pub(super) fn category_items(&self, ctx: &GameContext) -> Vec<Row> {
        match self.category.as_str() {
            "assistance" => self.assistance_items(),
            "difficulty" => vec![
                row(
                    dyn_label(|s| format!("Driving mode: {}", pace_label(s))),
                    adjust(|s, ctx, d| s.cycle_pace(ctx, d)),
                    if crate::device::phone() {
                        "How fast the clock runs and how hard the road pushes. \
                     Relaxed passes about ten minutes of road and clock each \
                     real minute, with more time to react to hazards, gentler \
                     damage and fatigue, and calmer speech. Standard keeps \
                     normal pressure at about twenty minutes each real minute. \
                     Real time keeps Standard's pressure and runs the clock at \
                     real speed, matched to this device's date and time. \
                     Switching never changes your hours of service or the time \
                     left on a delivery. You can also switch from the pause \
                     menu during a drive. The change starts when the truck next stops."
                    } else {
                        "How fast the clock runs and how hard the road pushes. \
                     Relaxed passes about ten minutes of road and clock each \
                     real minute, with more time to react to hazards, gentler \
                     damage and fatigue, and calmer speech. Standard keeps \
                     normal pressure at about twenty minutes each real minute. \
                     Real time keeps Standard's pressure and runs the clock at \
                     real speed, matched to your computer's date and time. \
                     Switching never changes your hours of service or the time \
                     left on a delivery. You can also switch from the pause \
                     menu during a drive. The change starts when the truck next stops."
                    },
                ),
                row(
                    dyn_label(|s| format!("Driving physics: {}", driving_physics_label(s))),
                    adjust(|s, ctx, d| s.cycle_driving_physics(ctx, d)),
                    "Chill lets the truck and its freight take harder bends, stops and slick \
                     roads, and severe fatigue only warns you. Realistic is the full simulation.",
                ),
                row(
                    dyn_label(|s| format!("Hours of service: {}", hos_label(s))),
                    adjust(|s, ctx, d| s.cycle_hos(ctx, d)),
                    "Relaxed: a daily driving limit, a 30-minute break and a nightly rest. \
                     Fines are lighter and inspections fewer. Realistic adds the work day and \
                     weekly hours, which a 34-hour restart resets. The limits follow the country \
                     you are driving in.",
                ),
                row(
                    dyn_label(|s| format!("Road hazards: {}", road_hazards_label(s))),
                    adjust(|s, ctx, d| s.cycle_road_hazards(ctx, d)),
                    "Normal keeps standard random road hazards like debris, wildlife, and \
                     sudden obstructions ahead. Rare makes random road hazards much less \
                     frequent.",
                ),
                touch_help::with_touch(
                    row(
                        dyn_label(|s| {
                            format!(
                                "Hours of service planning hints: {}",
                                if s.hos_planning_hints { "On" } else { "Off" }
                            )
                        }),
                        adjust(|s, ctx, d| s.toggle_hos_planning_hints(ctx, d)),
                        "Early advice to stop for a break or sleep while you still have time, \
                     plus the last stop you can legally reach. While rolling, {{rest}} \
                     plans the recommended stop, and pressing it again cancels. With \
                     Driving speech on Standard, one hint comes before the next hours \
                     warning. On Quiet or Urgent only, there is no hint. It also warns \
                     about chain laws. At the dispatch board, it warns when the load \
                     crosses a road that needs chains and the terminal garage can still \
                     sell you a set. On the road, it warns when a posted chain law covers \
                     your truck. It never buys anything. Hours warnings and readout keys \
                     work whether this is on or off.",
                    ),
                    touch_help::hos_hints,
                ),
                // The overspeed warning no longer has a row. It armed at the
                // same 5-over pace predictive cruise itself holds, so it
                // chimed at drivers for a speed the truck picked, and the
                // setting existed to switch that off. It now arms above
                // cruise's pace and below the enforcement leeway, which
                // leaves nothing worth turning off.
                back_row(),
            ],
            "world" => vec![
                row(
                    dyn_label(|s| {
                        format!(
                            "Weather source: {}",
                            if s.real_weather {
                                "real world"
                            } else {
                                "simulated"
                            }
                        )
                    }),
                    adjust(|s, ctx, d| s.toggle_real_weather(ctx, d)),
                    "Real world uses live city conditions when available. It also \
                     uses active weather warnings along your route. \
                     Dispatch plans around a blizzard, ice storm, hurricane or \
                     tornado warning, and you hear a warning as you drive into it.",
                ),
                row(
                    dyn_label(|s| {
                        format!(
                            "Traffic source: {}",
                            if s.real_traffic {
                                "real time"
                            } else {
                                "simulated"
                            }
                        )
                    }),
                    adjust(|s, ctx, d| s.toggle_real_traffic(ctx, d)),
                    "Real time uses live incident reports from state road \
                     information services when available.",
                ),
                row(
                    dyn_label(|s| {
                        format!(
                            "Fuel prices: {}",
                            if s.real_fuel_prices {
                                "this week's national average"
                            } else {
                                "simulated"
                            }
                        )
                    }),
                    adjust(|s, ctx, d| s.toggle_real_fuel_prices(ctx, d)),
                    "This week's national average puts the federal weekly diesel survey \
                     price at every pump, with each region's usual difference on top. \
                     Simulated draws a price per region for the session.",
                ),
                row(
                    dyn_label(|s| {
                        format!(
                            "Parking source: {}",
                            if s.real_parking {
                                "real time"
                            } else {
                                "simulated"
                            }
                        )
                    }),
                    adjust(|s, ctx, d| s.toggle_real_parking(ctx, d)),
                    "Real time uses live truck parking from state parking \
                     systems when available.",
                ),
                row(
                    dyn_label(|s| {
                        format!(
                            "Live weather controls calendar: {}",
                            on_off(s.live_weather_controls_calendar)
                        )
                    }),
                    adjust(|s, ctx, d| s.toggle_live_weather_calendar(ctx, d)),
                    "On, live weather uses today's real date and season. Off, \
                     the career date advances at midnight and seasons pass while \
                     weather still comes from the real world.",
                ),
                row(
                    dyn_label(|s| format!("Facility streets: {}", on_off(s.facility_streets))),
                    adjust(|s, ctx, d| s.toggle_facility_streets(ctx, d)),
                    if crate::device::phone() {
                        "On, you drive the real streets between the highway and a \
                     facility, turn by turn. Off, the exit \
                     ramp ends at the facility gate, and no exit has a light or \
                     stop sign. A loaded run leaves straight onto the highway, \
                     and a pickup in town is one stretch of road. \
                     The change applies from your next drive."
                    } else {
                        "On, you drive the real streets between the highway and a \
                     facility, turn by turn. Off works as in version 1.8. The exit \
                     ramp ends at the facility gate, and no exit has a light or \
                     stop sign. A loaded run leaves straight onto the highway, \
                     and a pickup in town is one stretch of road. \
                     The change applies from your next drive."
                    },
                ),
                back_row(),
            ],
            "controls" => self
                .controls_rows(ctx)
                .into_iter()
                .map(|(row, _)| row)
                .collect(),
            "audio" => self.audio_items(),
            "speech" => {
                let mut items: Vec<Row> = self
                    .speech_control_specs(ctx)
                    .into_iter()
                    .map(|spec| {
                        let touch = speech_touch_help(spec.help);
                        let row = row(spec.label, spec.action, spec.help);
                        match touch {
                            Some(touch) => row.touch_help(touch),
                            None => row,
                        }
                    })
                    .collect();
                items.push(back_row());
                items
            }
            "reports" => {
                let mut items = vec![row(
                    dyn_label(|s| {
                        format!(
                            "Ask to report a problem after a crash: {}",
                            on_off(s.crash_report_offer)
                        )
                    }),
                    adjust(|s, ctx, d| s.toggle_crash_report_offer(ctx, d)),
                    if crate::device::phone() {
                        "On, the main menu offers to send a report if the game stopped while \
                         you were playing last time, with that run's log attached."
                    } else {
                        "On, the main menu offers to send a report when the game closed \
                         without quitting the last time, with that run's log attached."
                    },
                )];
                if !crate::device::iphone() {
                    items.push(
                        MenuItem::new(
                            "Where the game log is saved",
                            |s: &mut SettingsCategoryState, ctx| s.say_log_location(ctx),
                        )
                        .help(
                            "The session log records everything the game said out \
                             loud. Report a problem attaches it for you.",
                        ),
                    );
                }
                items.push(back_row());
                items
            }
            _ => self.update_items(ctx),
        }
    }

    fn audio_items(&self) -> Vec<Row> {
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
                dyn_label(|s| format!("Road noise volume: {} percent", pct(s.road_noise_volume))),
                adjust(|s, ctx, d| s.volume(ctx, "road_noise_volume", 0.1 * d as f64)),
                "The steady sound of the tires on the road. It rises with speed.",
            ),
            row(
                dyn_label(|s| {
                    format!("Road surface volume: {} percent", pct(s.road_surface_volume))
                }),
                adjust(|s, ctx, d| s.volume(ctx, "road_surface_volume", 0.1 * d as f64)),
                "The thump of pavement seams and bridge joints under the wheels, and the tires' hum on steel grate decks.",
            ),
            row(
                dyn_label(|s| format!("Engine sounds volume: {} percent", pct(s.engine_volume))),
                adjust(|s, ctx, d| s.volume(ctx, "engine_volume", 0.1 * d as f64)),
                "Engine start, shutdown, and running engine sounds, with the turbo and the rear axle's whine.",
            ),
            row(
                dyn_label(|s| format!("Engine sound: {}", s.engine_voice_mode().label())),
                adjust(|s, ctx, d| s.toggle_engine_voice(ctx, d)),
                "Truck-specific uses generated sounds tailored to the selected truck. Recorded Mack uses the \
                 original licensed multisample regardless of truck. Classic is the original \
                 single engine loop. Changes apply at once, even while driving.",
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
