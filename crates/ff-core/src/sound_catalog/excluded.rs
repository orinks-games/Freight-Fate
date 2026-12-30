//! The sounds Learn game sounds deliberately does not teach, and the ones
//! that wait on a recording before it can.

const TRAIN_VARIATION: &str =
    "Alternate speeds, traction, cab filters and impacts in the four train demonstrations.";
const DRIVER_WINDOW: &str =
    "The driver window, right after the key that moved it, which says what changed.";

const FREIGHT_HANDLING: &str =
    "Loading, unloading, or swapping a trailer while waiting at a facility.";
const EQUIPMENT: &str = "Ordinary cab or trailer equipment operation.";
const MANEUVER: &str = "Routine response to a driving control.";
const WIPERS: &str = "Routine wiper motion or a variation of the dry wiper squeak.";
const ROAD_WEATHER: &str =
    "Ambient road or weather sound. Distinct windshield conditions have their own entries.";

// What is deliberately not taught, and why. An exclusion is a decision on the
// record, not a gap: the completeness test fails on any played cue that is
// neither catalogued above nor listed here. A trailing "/*" excludes a whole
// folder.
//
// vehicle/road is in NEITHER list: it is catalogued twice, as Road noise (the
// bed itself, by its everyday name) and as Where you sit in the lane (its
// pan, which is what teaches a decision).
pub const SELF_EXPLANATORY: &[(&str, &str)] = &[
    ("train/axle_clack_1_sealed", TRAIN_VARIATION),
    ("train/axle_clack_2_sealed", TRAIN_VARIATION),
    ("train/axle_clack_3_sealed", TRAIN_VARIATION),
    ("train/axle_clack_4_sealed", TRAIN_VARIATION),
    ("train/axle_clack_5", TRAIN_VARIATION),
    ("train/axle_clack_5_sealed", TRAIN_VARIATION),
    ("train/axle_clack_6", TRAIN_VARIATION),
    ("train/axle_clack_6_sealed", TRAIN_VARIATION),
    ("train/cars_fast_loop", TRAIN_VARIATION),
    ("train/cars_fast_loop_sealed", TRAIN_VARIATION),
    ("train/cars_mid_loop_sealed", TRAIN_VARIATION),
    ("train/cars_slow_loop", TRAIN_VARIATION),
    ("train/cars_slow_loop_sealed", TRAIN_VARIATION),
    ("train/crossing_ebell_loop_sealed", TRAIN_VARIATION),
    ("train/crossing_mechanical_loop", TRAIN_VARIATION),
    ("train/crossing_mechanical_loop_sealed", TRAIN_VARIATION),
    ("train/electric_loop", TRAIN_VARIATION),
    ("train/electric_loop_sealed", TRAIN_VARIATION),
    ("train/horn_ca_sealed", TRAIN_VARIATION),
    ("train/horn_e2", TRAIN_VARIATION),
    ("train/horn_e2_sealed", TRAIN_VARIATION),
    ("train/horn_s3l", TRAIN_VARIATION),
    ("train/horn_s3l_sealed", TRAIN_VARIATION),
    ("train/horn_s5t", TRAIN_VARIATION),
    ("train/horn_s5t_sealed", TRAIN_VARIATION),
    ("train/horn_us_sealed", TRAIN_VARIATION),
    ("train/loco_bell_loop", TRAIN_VARIATION),
    ("train/loco_bell_loop_sealed", TRAIN_VARIATION),
    ("train/loco_four_loop", TRAIN_VARIATION),
    ("train/loco_four_loop_sealed", TRAIN_VARIATION),
    ("train/loco_idle_loop", TRAIN_VARIATION),
    ("train/loco_idle_loop_sealed", TRAIN_VARIATION),
    ("train/loco_power_loop", TRAIN_VARIATION),
    ("train/loco_power_loop_sealed", TRAIN_VARIATION),
    ("train/overhead_loop", TRAIN_VARIATION),
    ("train/overhead_loop_sealed", TRAIN_VARIATION),
    ("train/passenger_loop", TRAIN_VARIATION),
    ("train/passenger_loop_sealed", TRAIN_VARIATION),
    ("train/release_ca", TRAIN_VARIATION),
    ("train/release_ca_sealed", TRAIN_VARIATION),
    ("train/release_e2", TRAIN_VARIATION),
    ("train/release_e2_sealed", TRAIN_VARIATION),
    ("train/release_s3l", TRAIN_VARIATION),
    ("train/release_s3l_sealed", TRAIN_VARIATION),
    ("train/release_s5t", TRAIN_VARIATION),
    ("train/release_s5t_sealed", TRAIN_VARIATION),
    ("train/release_us", TRAIN_VARIATION),
    ("train/release_us_sealed", TRAIN_VARIATION),
    ("train/tire_rail_1", TRAIN_VARIATION),
    ("train/tire_rail_2", TRAIN_VARIATION),
    ("train/tire_rail_3", TRAIN_VARIATION),
    ("poi/swap_loaded", FREIGHT_HANDLING),
    ("poi/swap_empty", FREIGHT_HANDLING),
    ("poi/freight_load", FREIGHT_HANDLING),
    ("poi/freight_unload", FREIGHT_HANDLING),
    ("poi/bulk_load", FREIGHT_HANDLING),
    ("poi/bulk_unload", FREIGHT_HANDLING),
    ("poi/cattle_load", FREIGHT_HANDLING),
    ("poi/cattle_unload", FREIGHT_HANDLING),
    ("cab/fan", EQUIPMENT),
    ("vehicle/apu_start", EQUIPMENT),
    ("vehicle/apu_stop", EQUIPMENT),
    ("vehicle/apu_diesel", EQUIPMENT),
    ("vehicle/reefer_engage", EQUIPMENT),
    ("vehicle/reefer_unit", EQUIPMENT),
    ("vehicle/reefer_compressor", EQUIPMENT),
    ("vehicle/turbo_spool", EQUIPMENT),
    ("vehicle/turbo_blowoff", EQUIPMENT),
    ("vehicle/brake_hiss_bed", MANEUVER),
    ("vehicle/gear_shift", MANEUVER),
    ("vehicle/reverse", MANEUVER),
    ("cab/splitter_click", MANEUVER),
    ("cab/wiper_swipe", WIPERS),
    ("cab/wiper_swipe_low_a", WIPERS),
    ("cab/wiper_swipe_low_b", WIPERS),
    ("cab/wiper_swipe_high_a", WIPERS),
    ("cab/wiper_swipe_high_b", WIPERS),
    ("cab/wiper_squeak_high_a", WIPERS),
    ("cab/wiper_squeak_high_b", WIPERS),
    ("vehicle/tread_hum", ROAD_WEATHER),
    ("vehicle/concrete_roll", ROAD_WEATHER),
    ("vehicle/grooved_roll", ROAD_WEATHER),
    ("vehicle/gravel_roll", ROAD_WEATHER),
    ("vehicle/tire_spray", ROAD_WEATHER),
    ("vehicle/slipstream", ROAD_WEATHER),
    ("weather/dock_canopy", ROAD_WEATHER),
    ("weather/yard_rain", ROAD_WEATHER),
    ("weather/rain_light", ROAD_WEATHER),
    ("weather/rain_heavy", ROAD_WEATHER),
    ("weather/rain_ice", ROAD_WEATHER),
    ("weather/snow_wind", ROAD_WEATHER),
    ("weather/wind", ROAD_WEATHER),
    ("weather/thunder", ROAD_WEATHER),
    ("weather/cab_roof_light", ROAD_WEATHER),
    ("weather/cab_roof_heavy", ROAD_WEATHER),
    ("weather/cab_roof_ice", ROAD_WEATHER),
    (
        "cab/rain_glass_heavy",
        "A heavier variation of the windshield rain reference.",
    ),
    (
        "action/*",
        "Replacement files for logical driving cues and menu feedback.",
    ),
    (
        "engine_stereo/start",
        "An engine starting, immediately after you started it.",
    ),
    ("engine_stereo/idle", "It is the running engine."),
    ("cab/diesel", "Low-rev layer of the running engine."),
    ("diesel/*", "The selected truck's running engine."),
    ("vehicle/cab_turbine", "The turbo spool heard from the cab."),
    (
        "vehicle/cab_turbine_release",
        "Optional cab turbine pressure-release recording.",
    ),
    ("engine_stereo/low", "It is the running engine."),
    ("engine_stereo/midhigh", "It is the running engine."),
    ("engine_stereo/high", "It is the running engine."),
    // The pull and coast layers of each band, and the stepped loops, are the
    // same running engine under or off load.
    ("engine_stereo/idle_pull", "It is the running engine."),
    ("engine_stereo/idle_coast", "It is the running engine."),
    ("engine_stereo/low_pull", "It is the running engine."),
    ("engine_stereo/low_coast", "It is the running engine."),
    ("engine_stereo/mid_pull", "It is the running engine."),
    ("engine_stereo/mid_coast", "It is the running engine."),
    ("engine_stereo/midhigh_pull", "It is the running engine."),
    ("engine_stereo/midhigh_coast", "It is the running engine."),
    ("engine_stereo/high_pull", "It is the running engine."),
    ("engine_stereo/high_coast", "It is the running engine."),
    // The cab blends these six recordings continuously. Keep p1310 available
    // for The engine lean, where the direction tells the player how to steer.
    ("engine_stereo/ladder/bands", "It is the running engine."),
    ("engine_stereo/ladder/idle", "The engine at idle."),
    ("engine_stereo/ladder/p1100", "The engine under load."),
    ("engine_stereo/ladder/p1389", "The engine under load."),
    ("engine_stereo/ladder/p1716", "The engine under load."),
    ("engine_stereo/ladder/c1110", "The engine coasting."),
    ("engine_stereo/ladder/c1710", "The engine coasting."),
    (
        "engine_stereo/shutdown",
        "An engine stopping, immediately after you stopped it.",
    ),
    (
        "engine_classic/idle",
        "The same engine, in its earlier sound.",
    ),
    (
        "engine/start",
        "An engine starting, immediately after you started it.",
    ),
    (
        "engine/shutdown",
        "An engine stopping, immediately after you stopped it.",
    ),
    (
        "weather/rain_loop",
        "Legacy rain bed superseded by the named rain cues.",
    ),
    (
        "weather/fog_horn",
        "Legacy fog bed. Fog is now conveyed by driving callouts.",
    ),
    // Includes occasional wildlife calls as well as the continuous outside beds.
    ("ambient/*", "Scene, not a cue: no decision attached."),
    ("music/*", "Songs."),
    (
        "ui/*",
        "Menu feedback, learned in the first ten seconds of the main menu.",
    ),
    (
        "radio/fm_hiss_loop",
        "Static means weak signal to anyone who has owned a radio, and the \
         station dropping is spoken aloud when it happens.",
    ),
    (
        "radio/picket",
        "The fringe flutter, same reason as the hiss bed.",
    ),
    (
        "radio/static_burst",
        "Plays under a spoken line that already explains it.",
    ),
    (
        "vehicle/road_joint",
        "A small debris strike under the wheels.",
    ),
    // The seam and bridge joint banks, by the base their cuts are played by.
    (
        "vehicle/seam_steer",
        "Pavement seams: texture, not a decision.",
    ),
    ("vehicle/seam_drive", "As the steer axle's seam."),
    (
        "vehicle/bridge_joint",
        "The joint at a bridge end: texture, not a decision.",
    ),
    (
        "vehicle/grate_hum",
        "Tires on a steel grate bridge deck: texture, not a decision.",
    ),
    (
        "vehicle/bridge_deck",
        "Hollow resonance of a concrete bridge deck: texture, not a decision.",
    ),
    ("vehicle/truck_door", "A door."),
    (
        "vehicle/asphalt",
        "Replacement recording for the road noise lesson.",
    ),
    // Listed one by one rather than as "cab/*": the windshield's frost, fog
    // and clear cues live in the same folder and ARE taught.
    ("cab/window_motor", DRIVER_WINDOW),
    ("cab/window_lower_switch", DRIVER_WINDOW),
    ("cab/window_raise_switch", DRIVER_WINDOW),
    ("cab/window_lower", DRIVER_WINDOW),
    ("cab/window_raise", DRIVER_WINDOW),
    ("cab/window_bottom", DRIVER_WINDOW),
    ("cab/window_seal", DRIVER_WINDOW),
    ("cab/wind", "The wind through the open window, same reason."),
    ("cab/blower", "Replacement recording for the cab fan."),
    ("cab/ac_clutch", "As the fan."),
    (
        "cab/switch_rocker",
        "Dash rocker switch click right after flipping a cab toggle.",
    ),
    (
        "cab/switch_detent",
        "Selector detent click right after stepping a multi-position cab switch.",
    ),
    (
        "cab/switch_cruise",
        "Cruise control switch or dial click right after adjusting cruise or high idle.",
    ),
    (
        "cab/switch_radio",
        "Radio button or dial click right after operating the cab radio.",
    ),
    ("controls/*", "The selected truck's own dash control sound."),
    (
        "traffic/field/*",
        "Listening-mode edits of the passing vehicle cues.",
    ),
    (
        "cab/blade_wet_low_a",
        "Replacement recording for the wiper swipe.",
    ),
    (
        "cab/blade_wet_low_b",
        "Replacement recording for the wiper swipe.",
    ),
    (
        "cab/blade_wet_high_a",
        "Replacement recording for the wiper swipe.",
    ),
    (
        "cab/blade_wet_high_b",
        "Replacement recording for the wiper swipe.",
    ),
    (
        "cab/blade_dry_low_a",
        "Replacement recording for the wiper squeak.",
    ),
    (
        "cab/blade_dry_low_b",
        "Replacement recording for the wiper squeak.",
    ),
    (
        "cab/blade_dry_high_a",
        "Replacement recording for the wiper squeak.",
    ),
    (
        "cab/blade_dry_high_b",
        "Replacement recording for the wiper squeak.",
    ),
    (
        "cab/drops_heavy",
        "Optional rain-on-glass replacement recording.",
    ),
    (
        "weather/distant_roll",
        "Optional thunder replacement recording.",
    ),
    ("weather/crosswind", "Optional wind replacement recording."),
    (
        "weather/snow_gust",
        "Optional snow-wind replacement recording.",
    ),
    ("vehicle/fuel_pump", "A fuel pump, at a fuel pump."),
    ("vehicle/horn", "The player is holding the horn key."),
    ("vehicle/horn_dual", "The selected truck's air horn."),
    ("vehicle/horn_long", "The selected truck's air horn."),
    ("vehicle/horn_bright", "The selected truck's air horn."),
    (
        "vehicle/brake_clunk",
        "The brake valve as you press the pedal, right after you pressed it.",
    ),
    (
        "vehicle/driveline_whine",
        "The rear axle under load: texture, not a decision.",
    ),
    ("vehicle/shift_manual", "Banked gear changes, same reason."),
    ("vehicle/shift_auto", "Banked gear changes, same reason."),
    ("vehicle/shift_cab", "Banked gear changes, same reason."),
    (
        "assist/lane_keep_dropout",
        "Nothing in play starts a lane keeping dropout: lane keeping stays \
         on in snow and freezing rain (Orinks, 2026-11-27). Only a staged \
         scenario sounds it.",
    ),
    (
        "traffic/car_pass",
        "A vehicle going past sounds like a vehicle going past.",
    ),
    (
        "traffic/listen_headphones",
        "Used by Test listening mode to compare output mixes in Audio settings.",
    ),
    (
        "traffic/listen_speakers",
        "Used by Test listening mode to compare output mixes in Audio settings.",
    ),
    ("traffic/box_truck_pass", "As the car pass."),
    ("traffic/semi_pass", "As the car pass."),
    ("traffic/pickup_pass", "As the car pass."),
    ("traffic/motorcycle_pass", "As the car pass."),
    ("traffic/bus_pass", "As the car pass."),
    ("traffic/tractor_pass", "As the car pass."),
    // Cross traffic at a ramp terminal drives through in front of the
    // stopped truck: same reasoning as the passes, a vehicle crossing
    // sounds like a vehicle crossing, and the terminal callout has
    // already named the intersection it belongs to.
    ("traffic/box_truck_cross", "As the car cross."),
    ("traffic/semi_cross", "As the car cross."),
    ("traffic/pickup_cross", "As the car cross."),
    ("traffic/motorcycle_cross", "As the car cross."),
    ("traffic/bus_cross", "As the car cross."),
    ("traffic/tractor_cross", "As the car cross."),
    // Traffic sounds follow real NPC vehicles every frame (2026-10-08): a
    // vehicle sounds like a vehicle where it is, and the bed under them is
    // the road being as busy as it is.
    (
        "traffic/car_cross",
        "A cross-traffic reaction that accompanies a spoken violation report.",
    ),
    ("traffic/pickup_loop", "As the car loop."),
    ("traffic/box_truck_loop", "As the car loop."),
    ("traffic/semi_loop", "As the car loop."),
    ("traffic/motorcycle_loop", "As the car loop."),
    ("traffic/bus_loop", "As the car loop."),
    ("traffic/tractor_loop", "As the car loop."),
    ("traffic/trooper_loop", "As the car loop."),
    ("traffic/car_loop_2", "As the car loop."),
    ("traffic/car_loop_3", "As the car loop."),
    ("traffic/suv_loop", "As the car loop."),
    ("traffic/suv_loop_2", "As the car loop."),
    ("traffic/minivan_loop", "As the car loop."),
    ("traffic/sports_car_loop", "As the car loop."),
    ("traffic/pickup_loop_2", "As the car loop."),
    ("traffic/rv_loop", "As the car loop."),
    ("traffic/semi_loop_2", "As the car loop."),
    ("traffic/semi_loop_3", "As the car loop."),
    ("traffic/tanker_loop", "As the car loop."),
    ("traffic/car_hauler_loop", "As the car loop."),
    ("traffic/motorcycle_loop_2", "As the car loop."),
    (
        "traffic/highway_bed",
        "Distant freeway traffic: texture, not a decision.",
    ),
    (
        "traffic/distant_freeway",
        "Replacement recording for the distant freeway traffic bed.",
    ),
    (
        "poi/facility_gate",
        "Ambient bed for a place the game has already named.",
    ),
    (
        "poi/rest_stop_night",
        "Ambient bed for a place the game has already named.",
    ),
    (
        "facility/dock_gate",
        "Menu feedback at a facility, not a road cue.",
    ),
    (
        "poi/dock_and_deliver",
        "The short fallback for older freight handling sound packs.",
    ),
];

/// Cues the game plays once their recordings are in the sound pack, and
/// stands a spoken line in for until then. They carry a decision, so they are
/// taught the day they exist; the coverage test fails once the pack carries
/// one of them, which is the reminder.
pub const AWAITING_RECORDINGS: &[(&str, &str)] = &[];
