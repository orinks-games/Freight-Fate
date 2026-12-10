//! The Difficulty and hours of service rows, and their Left/Right actions.

use super::{adjust, back_row, dyn_label, row, touch_help, Row};
use crate::states::main_menu::settings::Adjust;
use crate::states::main_menu::settings_actions::{
    driving_physics_label, hos_label, pace_label, road_hazards_label, towns_on_highway_label,
};

/// Help for Towns on the highway (director's wording, brief 13).
const TOWNS_ON_HIGHWAY_HELP: &str = "Hold highway speed keeps the highway's limit through a \
     town the route only passes. Slow for towns plays every posted limit. Real time always \
     plays every posted limit.";

/// The rows, in order. Towns on the highway follows Driving mode: it acts
/// only under a compressed driving mode.
pub(super) fn difficulty_rows() -> Vec<Row> {
    vec![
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
            dyn_label(|s| format!("Towns on the highway: {}", towns_on_highway_label(s))),
            adjust(|s, ctx, _d| s.toggle_towns_on_highway(ctx)),
            TOWNS_ON_HIGHWAY_HELP,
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
    ]
}

/// The Left/Right actions, one per row above.
pub(super) fn difficulty_actions() -> Vec<Adjust> {
    vec![
        adjust(|s, ctx, d| s.cycle_pace(ctx, d)),
        adjust(|s, ctx, _d| s.toggle_towns_on_highway(ctx)),
        adjust(|s, ctx, d| s.cycle_driving_physics(ctx, d)),
        adjust(|s, ctx, d| s.cycle_hos(ctx, d)),
        adjust(|s, ctx, d| s.cycle_road_hazards(ctx, d)),
        adjust(|s, ctx, d| s.toggle_hos_planning_hints(ctx, d)),
    ]
}
