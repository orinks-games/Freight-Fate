//! Settings categories whose rows depend on player choices.
use super::*;
use crate::states::main_menu::settings_actions::{speed_assist_label, steering_assist_label};

impl SettingsCategoryState {
    pub(super) fn update_items(&self, ctx: &GameContext) -> Vec<Row> {
        let mut items = vec![
            row(
            dyn_label(|s| {
                format!(
                    "Update channel: {}",
                    match update_channel(s).as_str() {
                        "alpha" => "alpha",
                        "beta" => "beta",
                        _ => "stable releases",
                    }
                )
            }),
            adjust(|s, ctx, d| s.toggle_update_channel(ctx, d)),
            "Stable releases, beta testing, or early alpha builds.",
            ),
            row(
                dyn_label(|s| {
                    format!(
                        "Use GitHub mirror for updates: {}",
                        on_off(s.update_mirror_enabled)
                    )
                }),
                adjust(|s, ctx, d| s.toggle_update_mirror(ctx, d)),
                "Checks for and downloads updates through a GitHub mirror. Turn it on, then enter the mirror's address in GitHub mirror prefix, just below.",
            ),
        ];
        if ctx.settings.update_mirror_enabled {
            items.push(
                MenuItem::new(
                    dyn_label(|s| {
                        if s.update_mirror_prefix.is_empty() {
                            "GitHub mirror prefix: not set".to_string()
                        } else {
                            format!("GitHub mirror prefix: {}", s.update_mirror_prefix)
                        }
                    }),
                    |_s: &mut SettingsCategoryState, ctx| {
                        let prefix = ctx.settings.update_mirror_prefix.clone();
                        ctx.push_state(SettingsCategoryState::update_mirror_entry(
                            &prefix,
                        ))
                    },
                )
                .help(
                    "The mirror's address, put in front of every GitHub link. Use a mirror you trust: updates download through it.",
                ),
            );
        }
        items.push(
            MenuItem::new(
                "Check for updates",
                |_s: &mut SettingsCategoryState, ctx| ctx.push_state(UpdateCheckState::new()),
            )
            .help("Look for a new version now."),
        );
        items.push(back_row());
        items
    }

    pub(super) fn assistance_items(&self) -> Vec<Row> {
        let mut items = vec![
            row(
                dyn_label(|s| format!("Driving assistance preset: {}", assist_preset_label(s))),
                adjust(|s, ctx, d| s.cycle_assist_preset(ctx, d)),
                "Realistic turns on every assist except facility stopping assistance, sets descent speed control to Light, and leaves lane keeping off. Balanced adds partial lane keeping, Standard descent speed control, and facility stopping assistance. All assists turns on every assist, sets descent speed control to Strong, and sets lane keeping to full: the truck holds the lane, a tap changes lanes, and your destination exit is taken for you. Changing one assist makes this Custom. You still choose routes and handle yards and docks. Presets never change pacing, hours rules, transmission, weather, or hazards.",
            )
            .touch_help(Label::dynamic(|_s, ctx| touch_help::assist_preset(ctx))),
            row(
                dyn_label(|s| format!("Steering assist: {}", steering_assist_label(s))),
                adjust(|s, ctx, d| s.cycle_steering_assist(ctx, d)),
                "Sets steering and lane keeping independently of speed assists. Manual leaves steering and lane changes to you. Partial follows bends while you hold the lane. Full centers the lane and assists lane changes. Pair this with any speed assist level.",
            ),
            row(
                dyn_label(|s| format!("Speed assist: {}", speed_assist_label(s))),
                adjust(|s, ctx, d| s.cycle_speed_assist(ctx, d)),
                "Sets speed, braking, and descent control independently of steering. Manual leaves speed and jake braking to you. Light, Standard, and Strong step up descent, curve, exit, and emergency braking assistance. Pair this with any steering assist level.",
            ),
        ];
        for (field, label, help_text) in DRIVING_ASSIST_SPECS {
            let row = row(
                dyn_label(move |s| format!("{label}: {}", assist_value_text(s, field))),
                adjust(move |s, ctx, d| s.toggle_driving_assist(ctx, field, d)),
                help_text,
            );
            items.push(if touch_help::ASSISTS_WITH_TOUCH_HELP.contains(&field) {
                touch_help::with_touch(row, move |ctx| {
                    touch_help::assist(field, ctx).unwrap_or_default()
                })
            } else {
                row
            });
        }
        items.push(touch_help::with_touch(
            row_dyn_help(
                dyn_label(|s| format!("Lane keeping: {}", lane_keeping_label(s))),
                adjust(|s, ctx, d| s.cycle_lane_keeping(ctx, d)),
                |s| {
                    "How much of the steering the truck does. Full holds the lane, leaves a \
                 lane that a work zone closes, and takes your exits and open weigh \
                 stations without a signal, including the destination exit. On full, a tap \
                 of {{steer_left}} or {{steer_right}} changes lanes. Partial follows bends \
                 but lets the truck drift, and lane changes and speed are yours. Off \
                 drifts like a real truck. Bends are yours unless curve assistance is on, \
                 and every exit needs a signal and the exit lane. On partial or off, \
                 {lean}. Road noise sits where you are in the lane. At the lane's edge you \
                 hear a stutter as a tire touches the rumble strip, a buzz when it is \
                 fully on it, and gravel off the pavement. The Steering guide and Lane \
                 guide sound rows, under Audio, change which way to steer and what leans. \
                 Realistic sets this off, Balanced partial, All assists full."
                        .replace("{lean}", &steering_lean_text(s))
                },
            ),
            |ctx| touch_help::lane_keeping(ctx, &steering_lean_text(&ctx.settings)),
        ));
        items.push(row(
            dyn_label(|s| format!("Following gap: {}", acc_gap_label(s))),
            adjust(|s, ctx, d| s.cycle_acc_gap(ctx, d)),
            "How much room cruise leaves to the vehicle \
             ahead. Close is two and a half seconds, normal three, far \
             three and a half. Weather widens the gap whichever you \
             pick. All three stay clear of a following-too-close \
             citation. The preset above never changes it.",
        ));
        // Lane and edge cue volume moved to Audio, next to the Gameplay
        // cues volume it scales. It is a volume, and a second volume
        // control hiding in the assists list is how it came to be a row
        // nobody could explain.
        items.push(back_row());
        items
    }
}
