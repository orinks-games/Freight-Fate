//! The sounds Learn game sounds deliberately does not teach, and the ones
//! that wait on a recording before it can.

const DRIVER_WINDOW: &str =
    "The driver window, right after the key that moved it, which says what changed.";

// What is deliberately not taught, and why. An exclusion is a decision on the
// record, not a gap: the completeness test fails on any played cue that is
// neither catalogued above nor listed here. A trailing "/*" excludes a whole
// folder.
//
// vehicle/road is in NEITHER list: it is catalogued twice, as Road noise (the
// bed itself, by its everyday name) and as Where you sit in the lane (its
// pan, which is what teaches a decision).
pub const SELF_EXPLANATORY: &[(&str, &str)] = &[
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
    // Listed by manifest key rather than as "engine_stereo/ladder/*":
    // engine_stereo/ladder/p1310 is taught as The engine lean.
    ("engine_stereo/ladder/bands", "It is the running engine."),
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
    ("weather/*", "Rain, wind, snow and thunder name themselves."),
    (
        "weather/cab_roof_*",
        "Optional weather replacement recording.",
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
    (
        "vehicle/turbo_spool",
        "Turbocharger spool under engine load: texture, not a decision.",
    ),
    (
        "vehicle/turbo_blowoff",
        "Turbocharger pressure release on lift-off or shift: texture, not a decision.",
    ),
    ("vehicle/truck_door", "A door."),
    (
        "vehicle/asphalt",
        "Replacement recording for the road noise lesson.",
    ),
    (
        "vehicle/tread_hum",
        "Rolling tire tread under the main road noise.",
    ),
    (
        "vehicle/tire_spray",
        "Water thrown by the tires during wet-weather driving.",
    ),
    (
        "vehicle/apu_diesel",
        "The running APU confirmed by the cab switch.",
    ),
    (
        "vehicle/reefer_unit",
        "The running reefer confirmed by the cab switch.",
    ),
    (
        "vehicle/reefer_compressor",
        "The reefer's working cycle, reported in the truck status.",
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
    ("cab/fan", "The fan, right after the key that set it."),
    ("cab/blower", "Replacement recording for the cab fan."),
    ("cab/ac_clutch", "As the fan."),
    (
        "cab/splitter_click",
        "Range-split switch cue layered over manual 5-to-6 gear changes.",
    ),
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
        "cab/wiper_swipe",
        "The wipers at the speed you or Automatic wipers set: texture, not \
         a decision.",
    ),
    ("cab/wiper_squeak", "As the wiper swipe."),
    ("cab/wiper_squeak_high_a", "As the wiper swipe."),
    ("cab/wiper_squeak_high_b", "As the wiper swipe."),
    ("cab/wiper_squeak_low_a", "As the wiper swipe."),
    ("cab/wiper_squeak_low_b", "As the wiper swipe."),
    ("cab/wiper_swipe_high_a", "As the wiper swipe."),
    ("cab/wiper_swipe_high_b", "As the wiper swipe."),
    ("cab/wiper_swipe_low_a", "As the wiper swipe."),
    ("cab/wiper_swipe_low_b", "As the wiper swipe."),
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
    ("cab/rain_glass_light", "Rain on the glass names itself."),
    ("cab/rain_glass_medium", "Rain on the glass names itself."),
    ("cab/rain_glass_heavy", "Rain on the glass names itself."),
    (
        "cab/rain_glass_ice",
        "Freezing rain on the glass names itself.",
    ),
    (
        "cab/drops_light",
        "Optional rain-on-glass replacement recording.",
    ),
    (
        "cab/drops_medium",
        "Optional rain-on-glass replacement recording.",
    ),
    (
        "cab/drops_heavy",
        "Optional rain-on-glass replacement recording.",
    ),
    (
        "cab/drops_ice",
        "Optional freezing-rain-on-glass replacement recording.",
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
    ("vehicle/reverse", "A backup beeper while backing up."),
    ("vehicle/horn", "The player is holding the horn key."),
    (
        "vehicle/brake_squeal",
        "It means you braked hard, which you know.",
    ),
    (
        "vehicle/brake_clunk",
        "The brake valve as you press the pedal, right after you pressed it.",
    ),
    (
        "vehicle/driveline_whine",
        "The rear axle under load: texture, not a decision.",
    ),
    (
        "vehicle/brake_hiss_bed",
        "The air letting off after you released the brake pedal.",
    ),
    (
        "vehicle/gear_shift",
        "A gear change in a truck that is changing gear.",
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
    (
        "traffic/car_cross",
        "A vehicle crossing in front sounds like one.",
    ),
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
        "traffic/car_loop",
        "A vehicle near the cab sounds like one, where it is.",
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
pub const AWAITING_RECORDINGS: &[(&str, &str)] = &[(
    "livestock/*",
    "The cattle's footing behind the cab: settled, restless, scrambling, \
     one down, and a hit against the gate.",
)];
