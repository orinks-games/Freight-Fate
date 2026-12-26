//! What every road cue means, as data.
//!
//! Freight Fate teaches its cues at seventy miles an hour: the first time a
//! player hears one, something is already happening. That is fine for the engine
//! and useless for the edge ladder, the stop bar and the jake stages, where the
//! sound IS the information. This catalog is what the Learn game sounds screen
//! reads -- one entry per cue that carries a decision, with the recipe for
//! playing it exactly the way the road plays it.
//!
//! Rules this file lives by:
//!
//! * **Pure data.** No audio engine, no states. It is read by the screen and
//!   by tests, and it must stay cheap and headless.
//! * **Canonical nouns.** Every `name` is the word `docs/ontology.md` already
//!   uses. A catalog that invents a second name for the rumble strip is worse
//!   than no catalog.
//! * **Faithful recipes.** Volumes and pans are copied from the call site that
//!   plays the cue in the drive, so what a player learns here is what they hear
//!   out there. Panned cues demo both sides, because the side is the point.
//! * **Every exclusion is on the record.** A cue left out goes in
//!   [`SELF_EXPLANATORY`] with its reason, and the coverage test
//!   (`sound_catalog/coverage.rs`) fails on any sound key the game's source
//!   names that is in neither list.
//!
//! Port of `freight_fate/sound_catalog.py`. The demo sequencer that plays an
//! entry (`freight_fate/sound_demo.py`) is the [`demo`] submodule.

mod cab_and_road;
pub mod demo;

use cab_and_road::{CAB_EQUIPMENT, MONO_DIRECTIONS, ROAD_WEATHER, WINDSHIELD};

use crate::models::freight_handling::FreightHandling;

/// The stop bar's continuous tone. It has to be unmistakable -- it is the cue a
/// driver stops the truck by -- but at 0.85 it sat well above every
/// intermittent cue around it and read as jarring (Darren, 2026-08-15). A
/// continuous tone is inherently more present than a tick at the same level, so
/// it stays the loudest continuous cue at a level that no longer dominates the
/// cab. Lives here, with the catalog, so the road and the Learn game sounds
/// screen play it at one level and cannot drift apart.
pub const BAR_SOLID_VOLUME: f64 = 0.62;

mod types;
pub use types::{Cue, SoundCategory, SoundEntry};

// Lane and steering -----------------------------------------------------------
//
// The edge ladder is three structural textures, not one beep getting louder
// (sim/lane_guidance.edge_rung): clipping the strip is intermittent, fully on
// it is periodic, off the pavement is aperiodic gravel. They are catalogued in
// that order so the escalation is learnable as an escalation.

const LANE: SoundCategory = SoundCategory {
    name: "Lane and steering",
    entries: &[
        // The one cue on this screen you steer TOWARD. The guide is a pursuit
        // instrument: its target is `curve_steer - offset`, so drifting right
        // leans the bed left, and following the lean is what recovers the lane
        // (sim/lane_guidance.py, and the "follow the sound" note on
        // states/driving_updates.py::_update_lane_guidance_audio). Every other
        // panned cue here is the opposite -- the rumble strip comes from the
        // side you are drifting toward and you steer away from it. If that
        // inversion ever reads as a mistake and someone "corrects" this text,
        // they will be teaching blind drivers to steer off the road.
        SoundEntry::new(
            "The engine lean",
            &[
                Cue::new("engine_stereo/ladder/p1310")
                    .fallback("engine_stereo/mid")
                    .volume(0.6)
                    .pan(-0.8)
                    .hold_s(2.0),
                Cue::new("engine_stereo/ladder/p1310")
                    .fallback("engine_stereo/mid")
                    .volume(0.6)
                    .pan(0.8)
                    .delay_s(2.4)
                    .hold_s(2.0),
            ],
            "The engine you always hear, leaning to one side. Steer toward the engine. It \
             leans the way the wheel should go: into a bend before you reach it, and away from the edge you \
             are drifting toward. It is the one sound here you follow rather than avoid. \
             It eases back to the middle as you make the turn or straighten out.",
        )
        // Says what the code does (states/driving_updates/cues.rs,
        // update_lane_guidance_audio): the turn half is never gated, the drift
        // half is, and the tone replaces the whole thing. The old text taught
        // that the lean never happens with the warning off, which was false
        // for every bend (review I10, 2026-09-19).
        .when(
            "Every bend and street corner, in every lane keeping mode. It \
             also leans to correct drift when lane keeping is partial or off \
             and lane departure warning is on. With the lane guide sound set to tone, the \
             engine stays centered and the tone leans instead. The Steering guide \
             row reverses which way to steer.",
        ),
        // The steady bed itself, by its everyday name: a player who hears a
        // sound rising with speed looks for "road noise" (Liam Erven's
        // stream, 2026-12-20). Centred, at the lane entry's level.
        SoundEntry::new(
            "Road noise",
            &[Cue::new("vehicle/road").volume(0.6).hold_s(3.0)],
            "The tires on the road. It starts when the truck rolls and rises \
             with speed. Road noise volume in Settings, Audio sets its level.",
        ),
        SoundEntry::new(
            "Where you sit in the lane",
            &[
                Cue::new("vehicle/road").volume(0.6).pan(-0.8).hold_s(2.0),
                Cue::new("vehicle/road")
                    .volume(0.6)
                    .pan(0.8)
                    .delay_s(2.4)
                    .hold_s(2.0),
            ],
            "The road noise under the truck, sitting where you are in your \
             lane rather than where you should be going. Drift left and it \
             goes left with you. It is quieter than the engine lean. The engine tells you \
             where to steer, and this tells you where you are.",
        )
        .when(
            "Lane keeping partial or off. On full lane keeping the truck \
             holds the lane for you and the road stays centered.",
        ),
        SoundEntry::new(
            "Rumble strip, clipped",
            &[
                Cue::new("vehicle/edge_clip")
                    .volume(0.5)
                    .pan(-0.7)
                    .hold_s(1.8),
                Cue::new("vehicle/edge_clip")
                    .volume(0.5)
                    .pan(0.7)
                    .delay_s(2.2)
                    .hold_s(1.8),
            ],
            "A tire is just catching the edge line on that side. You are \
             still in the lane. Steer gently away from it.",
        )
        .when("Lane keeping partial or off."),
        SoundEntry::new(
            "Rumble strip",
            &[
                Cue::new("vehicle/edge_strip")
                    .volume(0.7)
                    .pan(-0.7)
                    .hold_s(1.8),
                Cue::new("vehicle/edge_strip")
                    .volume(0.7)
                    .pan(0.7)
                    .delay_s(2.2)
                    .hold_s(1.8),
            ],
            "The whole tire is on the rumble strip on that side. Steer away now. Next \
             comes the gravel off the pavement.",
        )
        .when("Lane keeping partial or off."),
        SoundEntry::new(
            "Off the pavement",
            &[
                Cue::new("vehicle/edge_shoulder")
                    .volume(0.88)
                    .pan(-0.7)
                    .hold_s(2.0),
                Cue::new("vehicle/edge_shoulder")
                    .volume(0.88)
                    .pan(0.7)
                    .delay_s(2.4)
                    .hold_s(2.0),
            ],
            "Gravel. The truck has left the road surface on that side. Ease \
             back on: do not yank the wheel, and do not brake hard while a \
             trailer wheel is still in the dirt.",
        )
        .when(
            "Lane keeping partial or off. Across the centerline of an undivided road there \
             is no gravel. The rumble strip is the last sound before oncoming traffic, and \
             a warning is spoken.",
        ),
        SoundEntry::new(
            "Back in the lane",
            &[Cue::new("vehicle/lane_centered").volume(0.5)],
            "The soft chime that says you are centered again. It is the \
             all-clear after a drift, and it also marks a bend taken cleanly \
             when driving speech is set to Urgent only.",
        )
        .when(
            "The all-clear after a drift needs lane keeping partial or \
             off and lane-departure warning on. The short answer to a bend \
             needs curve callouts on and driving speech set to Urgent only.",
        ),
        SoundEntry::new(
            "Lane line crossed",
            &[
                Cue::new("vehicle/lane_line_cross").volume(0.7).pan(-0.6),
                Cue::new("vehicle/lane_line_cross")
                    .volume(0.7)
                    .pan(0.6)
                    .delay_s(1.2),
            ],
            "The tires rolling over the raised markers of a painted line. \
             You have changed lanes, whether you meant to or not. A quieter \
             version of it means you have crossed the same line again \
             straight away.",
        ),
        SoundEntry::new(
            "Lane locator",
            &[
                Cue::new("vehicle/lane_locator").volume(0.5).pan(-0.9),
                Cue::new("vehicle/lane_locator")
                    .volume(0.5)
                    .pan(-0.3)
                    .delay_s(1.0),
                Cue::new("vehicle/lane_locator")
                    .volume(0.5)
                    .pan(0.3)
                    .delay_s(2.0),
                Cue::new("vehicle/lane_locator")
                    .volume(0.5)
                    .pan(0.9)
                    .delay_s(3.0),
            ],
            "A soft tock, once a beat, panned to where the truck sits inside \
             its lane. You turn it on and off yourself with the lane locator \
             key, and it keeps ticking until you stop it. The demo \
             walks it from the left of the lane to the right.",
        )
        .when(
            "Lane keeping partial or off, above walking pace, and the lane \
             locator switched on.",
        ),
        SoundEntry::new(
            "Lane guide tone",
            &[
                Cue::new("guide/lane_guide_tone")
                    .volume(0.35)
                    .pan(-0.8)
                    .hold_s(1.6),
                Cue::new("guide/lane_guide_tone")
                    .volume(0.35)
                    .pan(0.8)
                    .delay_s(2.0)
                    .hold_s(1.6),
            ],
            "A soft note that leans toward the side to steer and stops when \
             you are straight again. It replaces the engine lean, which is the default.",
        )
        .when(
            "Lane guide sound set to tone, and lane departure warning \
             on with lane keeping off or partial. The Steering guide row \
             reverses it the same way it reverses the engine.",
        ),
        SoundEntry::new(
            "Rumble strip, single hit",
            &[Cue::new("vehicle/rumble_strip").volume(0.8)],
            "One hit of rumble strip with nothing held after it: a tired driver wandering, \
             or the truck catching the edge for a moment. If you did not steer, it is \
             fatigue. Find somewhere to stop.",
        ),
        SoundEntry::new(
            "Transverse strips",
            // Level rises with road speed at the call site; this is what a
            // hairpin approach sounds like, which is the only place they exist.
            &[Cue::new("vehicle/transverse_strips").volume(0.95)],
            "Grouped bars cut across the whole lane, not along its edge. Road agencies cut \
             these only before a curve that has killed people. Brake as soon as you hear \
             them. They are far enough back that braking now still makes the corner.",
        ),
        SoundEntry::new(
            "Mechanical blinker",
            // Three flasher cycles a side: one cycle is one tick and one tock,
            // and the rhythm is what a single cycle cannot teach.
            &[
                Cue::new("vehicle/turn_signal").volume(0.8).pan(-0.6),
                Cue::new("vehicle/turn_signal")
                    .volume(0.8)
                    .pan(-0.6)
                    .delay_s(0.9),
                Cue::new("vehicle/turn_signal")
                    .volume(0.8)
                    .pan(-0.6)
                    .delay_s(1.8),
                Cue::new("vehicle/turn_signal")
                    .volume(0.8)
                    .pan(0.6)
                    .delay_s(3.0),
                Cue::new("vehicle/turn_signal")
                    .volume(0.8)
                    .pan(0.6)
                    .delay_s(3.9),
                Cue::new("vehicle/turn_signal")
                    .volume(0.8)
                    .pan(0.6)
                    .delay_s(4.8),
            ],
            "A turn signal relay: a tick, then a softer tock, at a steady pace. With lane \
             keeping on full, a lane change plays it from the side you are moving toward, \
             and it ends with the sound of tires crossing the painted line. With lane \
             keeping partial or off, it follows your position in the lane while you steer, \
             and clicks off when the move ends. Signaling for an exit starts it on the \
             right. It runs until you take the ramp, cancel, or miss the exit, even after \
             the exit lane is set.",
        )
        .when(
            "The lane locator silences the clicks while you steer, but not an exit \
             signal.",
        ),
        SoundEntry::new(
            "Blinker off",
            // Quieter and from straight ahead, exactly as
            // update_steering_lane_cue and a canceled exit play it.
            &[Cue::new("vehicle/turn_signal_off").volume(0.45).pan(0.0)],
            "The turn signal stalk clicking back to the middle, from straight \
             ahead. You hear it when you straighten up after steering over, \
             when the exit lane is set, and when you cancel an exit while \
             its blinker is running. The move is finished.",
        )
        .when(
            "Straightening up clicks it off only with lane keeping partial or \
             off and the lane locator off. Canceling a running exit blinker \
             clicks it off in every mode.",
        ),
        SoundEntry::new(
            "Signal tone",
            &[
                Cue::new("vehicle/signal_tone").volume(0.8).pan(-0.6),
                Cue::new("vehicle/signal_tone")
                    .volume(0.8)
                    .pan(0.6)
                    .delay_s(1.2),
            ],
            "A short confirmation tone. It marks a \
             move you meant to make: crossing into another lane, easing onto the shoulder, \
             coming up a ramp, or taking the exit the route asked for. It does not mean the \
             exit lane is ready. The exit blinker keeps running until you take the ramp or \
             cancel.",
        ),
        // Synthesized in states/driving_core/assist_cues.rs, at the level and
        // side pan the lane update and the lane change keys play it.
        SoundEntry::new(
            "Blind spot chirp",
            &[
                Cue::new("assist/blind_spot_chirp").volume(0.85).pan(-0.75),
                Cue::new("assist/blind_spot_chirp")
                    .volume(0.85)
                    .pan(0.75)
                    .delay_s(1.2),
            ],
            "A quick, high double chirp from one side. A vehicle is in the \
             lane on that side, and you are steering or signaling toward it. \
             Stay in your lane until it has gone by. On full lane keeping, a \
             lane change you asked for waits for a gap and then goes.",
        )
        .when("Lane keeping partial or full."),
    ],
};

const AIR: SoundCategory = SoundCategory {
    name: "Air and brakes",
    entries: &[
        SoundEntry::new(
            "Air building",
            &[Cue::new("vehicle/air_pressurize").volume(0.6).hold_s(3.0)],
            "The compressor filling the tanks. The truck cannot move until \
             there is enough air in them, so start the engine, leave the \
             parking brake set, and wait for it to reach a hundred psi.",
        ),
        SoundEntry::new(
            "Air dryer purge",
            // The road prefers the cab recording where the pack has it
            // (states/driving_updates/air.rs).
            &[Cue::new("vehicle/air_dryer_purge_cab")
                .volume(0.65)
                .fallback("vehicle/air_dryer_purge")],
            "A short sharp pop from under the truck when the tanks reach \
             full and the compressor cuts out. Nothing is wrong. The air system is \
             working.",
        ),
        SoundEntry::new(
            "Low air buzzer",
            // One sounding, not a loop: the cab plays it once each time the
            // pressure crosses the line, and holding it here would invent a
            // buzzer that never stops.
            &[Cue::new("vehicle/low_air_buzzer").volume(0.7)],
            "Air pressure has fallen too low to brake safely. Stop using the \
             brakes, let the compressor catch up, and keep the parking brake \
             set until it does. Hard repeated braking is what empties the \
             tanks fastest.",
        ),
        SoundEntry::new(
            "Parking brake set",
            &[Cue::new("vehicle/brake_set").volume(0.65)],
            "The parking brake going on: a hard mechanical clunk of air \
             dumping. The truck will not move until you release it.",
        ),
        SoundEntry::new(
            "Parking brake released",
            &[Cue::new("vehicle/brake_release").volume(0.65)],
            "The parking brake coming off. You are free to roll, which also \
             means the truck can roll on a grade before you are ready.",
        ),
        SoundEntry::new(
            "Emergency brake",
            &[Cue::new("vehicle/ebrake")
                .volume(0.9)
                .fallback("vehicle/brake_air")],
            "The hardest stop the truck has. It is for a hazard you cannot \
             otherwise miss, or a stop you would otherwise overshoot, and it \
             is rough on the load.",
        ),
        SoundEntry::new(
            "Brake pedal air",
            &[Cue::new("vehicle/brake_air").volume(0.55)],
            "A short burst of air as the service brake is applied while rolling.",
        ),
        SoundEntry::new(
            "Service brake air release",
            &[Cue::new("vehicle/brake_hiss_bed")
                .volume(0.175)
                .fade_loop_ms(560)],
            "The short sigh of air as the service brake pedal is released.",
        ),
        SoundEntry::new(
            "Tire screech",
            &[Cue::new("vehicle/tire_screech").volume(0.9)],
            "The tires have lost their grip on the road. Ease off the brake, \
             throttle or steering, whichever you were using, rather than \
             adding more of it. On a wet or icy road this arrives at speeds \
             that would be fine on dry pavement.",
        ),
        SoundEntry::new(
            "Hot brake squeal",
            &[Cue::new("vehicle/brake_squeal").volume(0.8)],
            "The squeal of hot service brakes under pressure.",
        ),
    ],
};

// The jake growl is one synthesized loop per rpm band; the retard stage sets
// its level (JAKE_STAGE_GAIN in states/driving_updates.py). The three entries
// below demo the same 1600 rpm band at each stage's gain, so what a player
// learns is the step between stages rather than a change of pitch.
const ENGINE_BRAKE: SoundCategory = SoundCategory {
    name: "Engine brake, speed and shifting",
    entries: &[
        SoundEntry::new(
            "Engine brake, stage one",
            &[Cue::new("engine/jake_1600").volume(0.19).hold_s(2.5)],
            "Two cylinders braking: the lightest setting. Enough to hold \
             speed on a gentle grade without touching the brakes. Drivers \
             call this the jake.",
        ),
        SoundEntry::new(
            "Engine brake, stage two",
            &[Cue::new("engine/jake_1600").volume(0.49).hold_s(2.5)],
            "Four cylinders braking. The usual working setting on a long \
             descent. Drivers call this the jake.",
        ),
        SoundEntry::new(
            "Engine brake, stage three",
            &[Cue::new("engine/jake_1600").volume(0.76).hold_s(2.5)],
            "Six cylinders: everything the engine brake has. Loud enough \
             that towns ban it, which is what a no engine brake zone is \
             about. Drivers call this the jake.",
        ),
        SoundEntry::new(
            "Overspeed chime",
            &[Cue::new("vehicle/overspeed_chime").volume(0.65)],
            "You are over the posted limit here. It is not a ticket yet. The faster the chime repeats, the further over you \
             are.",
        )
        .when(
            "More than 7 miles per hour over the posted limit: past \
             anything cruise will do on its own, and short of where \
             a trooper can act on your speed.",
        ),
        SoundEntry::new(
            "Gear grind",
            &[Cue::new("vehicle/gear_grind").volume(1.0)],
            "The shift did not take. Clutch in properly and try the gear \
             again; grinding wears the box and leaves you without drive on a \
             grade.",
        )
        .when("Manual transmission only."),
        SoundEntry::new(
            "Gear change",
            &[Cue::new("vehicle/gear_shift")],
            "The sound of the transmission taking a gear.",
        ),
        SoundEntry::new(
            "Manual range split",
            &[Cue::new("cab/splitter_click")],
            "The pneumatic click when the manual transmission switches between low and high ranges.",
        ),
        SoundEntry::new(
            "Reverse beeper",
            &[Cue::new("vehicle/reverse").volume(0.4).hold_s(2.4)],
            "The repeating exterior beeper while the truck backs up.",
        ),
        // The assist earcons are synthesized in
        // states/driving_core/assist_cues.rs and played at full volume,
        // centred (driving_events/cruise.rs, driving_updates/curve_servo.rs).
        SoundEntry::new(
            "Cruise following",
            &[Cue::new("assist/keeper_lock")],
            "A low, rising two-note tone. Cruise has locked onto a slower \
             vehicle ahead and now matches its speed, down to a stop if the \
             queue stops. It lets go when that vehicle speeds up or leaves \
             your lane.",
        )
        .when(
            "Low-speed cruise on, with cruise holding the speed in a work \
             zone, a town or on city streets.",
        ),
        SoundEntry::new(
            "Curve assistance slowing",
            &[Cue::new("assist/curve_servo")],
            "A soft, falling two-note tone. Curve assistance has started \
             braking for the bend ahead and holds the truck at the bend's \
             speed through it. Your own brake hands the bend back to you.",
        )
        .when("Curve assistance on."),
    ],
};

const RAMPS: SoundCategory = SoundCategory {
    name: "Ramps and stop bars",
    entries: &[
        SoundEntry::new(
            "Stop bar tone",
            // Same level the road plays it at, so learning the cue teaches
            // what it will actually sound like out there.
            &[Cue::new("vehicle/bar_solid")
                .volume(BAR_SOLID_VOLUME)
                .hold_s(3.0)],
            "A continuous tone that means the stop bar is close enough that \
             you must already be stopping. It runs until you have stopped or \
             passed it. Treat it as the last warning, not the first.",
        ),
        SoundEntry::new(
            "Stop bar countdown",
            // Quickening as the bar nears; here at the spacing it has a few
            // hundred feet out, before it fuses into the solid tone above.
            &[
                Cue::new("vehicle/curve_bink").volume(0.9),
                Cue::new("vehicle/curve_bink").volume(0.9).delay_s(0.8),
                Cue::new("vehicle/curve_bink").volume(0.9).delay_s(1.4),
            ],
            "Beeps that come faster the closer the stop bar gets. When they run together \
             into the stop bar tone, you should already be nearly stopped.",
        ),
        SoundEntry::new(
            "Green light",
            &[Cue::new("events/ramp_light_green").volume(0.8)],
            "The signal at the bottom of the ramp is green. You may go \
             through without stopping if you are already rolling.",
        ),
        SoundEntry::new(
            "Red light",
            &[Cue::new("events/ramp_light_red").volume(0.7)],
            "The signal has gone red. Stop at the bar and wait for green. \
             Rolling through draws horns; going through at speed means cross \
             traffic hits the trailer.",
        ),
        SoundEntry::new(
            "Crossing traffic",
            &[Cue::new("traffic/car_cross").pan(-0.4)],
            "A car heard off to one side at the ramp intersection.",
        ),
    ],
};

const HAZARDS: SoundCategory = SoundCategory {
    name: "Hazards and the road",
    entries: &[
        SoundEntry::new(
            "Hazard warning",
            &[Cue::new("events/hazard_warning").volume(1.0)],
            "Something is in your path. Move to the lane the call names, or brake. Debris \
             with no lane open is taken at 30. Rockfall or a stopped car needs a stop. Tire debris gets \
             the road cue tone instead, because nothing brakes for it.",
        ),
        SoundEntry::new(
            "Hazard clear",
            &[Cue::new("events/hazard_clear").volume(0.75)],
            "You got past the hazard, and you can go back to normal speed. With driving \
             speech on Urgent only, this sound is the only confirmation. The collision \
             sound means the opposite, and the two sound nothing alike.",
        ),
        SoundEntry::new(
            "Collision",
            &[Cue::new("vehicle/collision").volume(0.9)],
            "You hit the hazard. A spoken damage figure follows. With driving speech on \
             Urgent only, this sound is the outcome, so learn it before you need it.",
        ),
        SoundEntry::new(
            "Construction zone",
            &[Cue::new("events/construction_zone")],
            "Roadwork ahead. The posted limit drops, a lane may close, and \
             the lane ending callout names which side. Move over when told or you \
             will go through the barrels.",
        ),
        SoundEntry::new(
            "Traffic slowing",
            &[Cue::new("events/traffic_slowing")],
            "The traffic in front of you is coming down in speed. Back off \
             the throttle before you need the brakes.",
        ),
        SoundEntry::new(
            "Turn ahead",
            &[Cue::new("events/turn_ahead")],
            "A street maneuver is coming on a local drive. The GPS then names the street \
             and the direction.",
        ),
        SoundEntry::new(
            "Turn left",
            &[Cue::new("events/turn_left").pan(-0.6)],
            "The next maneuver is a left. Be under the advised speed before \
             the corner: a loaded trailer off-tracks through a city turn.",
        ),
        SoundEntry::new(
            "Turn right",
            &[Cue::new("events/turn_right").pan(0.6)],
            "The next maneuver is a right. Be under the advised speed before the corner. A \
             right turn in a truck needs more room than it looks like it should.",
        ),
        SoundEntry::new(
            "State line",
            &[Cue::new("events/state_crossing")],
            "You have crossed into another state, and its name follows. Speed limits and \
             rules can change with it.",
        ),
        SoundEntry::new(
            "Toll charged",
            &[Cue::new("events/toll_charged")],
            "A toll gantry or plaza has billed the truck. Tolls are settled \
             at delivery, listed separately from anything you were fined.",
        ),
        SoundEntry::new(
            "Yawn",
            &[Cue::new("driver/yawn").volume(0.9)],
            "You are the one making this sound. Fatigue is building, faster \
             at night, and a tired driver drifts and reacts late. Plan a \
             stop rather than pushing through it.",
        ),
    ],
};

// The siren and the weigh-station bed are both scaled at runtime by how close
// the vehicle is to the cruiser or the scale; each entry below picks a
// representative level rather than the whole range.
//
// The marker and the pass are two entries, not one, because they are two
// different pieces of information. The marker is the warning the whole
// enforcement contract rests on -- it arrives before a post can observe you.
// The pass is the marker with a vehicle behind it, and it arrives AFTER the
// post is behind you (states/driving_enforcement.PASS_TRIGGER_MI), so it
// cannot be a warning about anything.
const ENFORCEMENT: SoundCategory = SoundCategory {
    name: "Enforcement",
    entries: &[
        SoundEntry::new(
            "Enforcement marker",
            // _play_enforcement_marker's own level for the pre-post warning,
            // centered: the marker says "a post is here", never which side.
            &[Cue::new("enforcement/signature").volume(0.75)],
            "A short pair of rising tones, twice over, straight ahead. An \
             enforcement post is about to be close enough to watch you, and \
             this arrives before it can see anything. Be at the limit the \
             moment you hear it: what you do after this tone is all an \
             officer sitting there has to go on.",
        )
        .when(
            "Always. Nothing turns it off. Every post that can cost you \
             anything sounds this first, and the radio is pulled down out of \
             the way so you can hear it.",
        ),
        SoundEntry::new(
            "Police car going by",
            // Marker first at PASS_BASE_VOLUME, vehicle PASS_MARKER_LEAD_S
            // behind it at the same pan; PASS_PAN is positive at a scale and
            // negative at every other post.
            &[
                Cue::new("enforcement/signature").volume(0.7).pan(-0.55),
                Cue::new("traffic/trooper_pass")
                    .volume(0.7)
                    .pan(-0.55)
                    .delay_s(0.2),
                Cue::new("enforcement/signature")
                    .volume(0.7)
                    .pan(0.55)
                    .delay_s(2.6),
                Cue::new("traffic/trooper_pass")
                    .volume(0.7)
                    .pan(0.55)
                    .delay_s(2.8),
            ],
            "The marker again, with a vehicle going past a fifth of a second \
             behind it. You have just passed an enforcement post and a marked \
             car is around it. This one is news, not a warning: it sounds \
             once you are already by, and it means an officer was sitting \
             there. The demo plays it on the left, the \
             side an ordinary post is on, and then on the right, the side a \
             weigh station is on.",
        )
        .when(
            "Past a post with an officer in it. An empty post is silent. \
             Never past a scale that is being worked: there the weigh \
             station approach sound carries the warning instead.",
        ),
        SoundEntry::new(
            "Siren",
            &[Cue::new("events/police_siren")
                .volume(0.8)
                .pan(-0.5)
                .hold_s(3.0)],
            "A trooper is pulling you over. Signal, brake, and stop on the \
             shoulder. Ignoring it is logged as evasion and costs far more \
             than the ticket would have. On the road it starts quiet and \
             grows over the first few seconds as the cruiser comes up behind \
             you; the demo holds one steady level, so the rise is the part \
             you will only hear out there.",
        ),
        SoundEntry::new(
            "Inspection warning",
            &[Cue::new("events/inspection_warning").volume(0.7)],
            "You are being looked at for something other than speed: visible \
             damage, no chains inside a chain control, or following far too \
             close.",
        ),
        SoundEntry::new(
            "Scale warning",
            &[Cue::new("events/weigh_station_warning").volume(0.7)],
            "A low thump, then a beep: an open weigh station is coming up. The call that \
             follows gives its distance, name and exit key.",
        ),
        SoundEntry::new(
            "Scale green light",
            &[Cue::new("events/scale_green").volume(0.8)],
            "A weigh-in-motion transponder cleared this truck as it \
             approached an open scale: keep rolling, no exit needed. It plays right after \
             the open scale notice, never instead of it.",
        )
        .when(
            "A weigh station transponder only. The fleet issues one \
             free at career level 4, or an owner-operator can subscribe from \
             Business status. Without one, every truck must pull into every open scale.",
        ),
        SoundEntry::new(
            "Scale red light",
            &[Cue::new("events/scale_red").volume(0.7)],
            "A weigh-in-motion transponder called this truck in anyway: \
             signal for the scale exit and pull in, the same as any driver \
             without a transponder. Compliant trucks are still red-lighted \
             sometimes, and an overweight load always is.",
        )
        .when(
            "A weigh station transponder only. The fleet issues one \
             free at career level 4, or an owner-operator can subscribe from \
             Business status.",
        ),
        SoundEntry::new(
            "Weigh station",
            // Deliberately louder and longer than the road plays it. This bed
            // is the quietest thing in the catalog by a wide margin -- a flat
            // ambience with no attack, sitting around -33 dBFS where the
            // median cue is -21 -- and on the road that is right, because it
            // works by swelling against engine and tyre noise. Demonstrated
            // in a silent menu at the road's own level it reads as nothing
            // happening at all (Shane, 2026-08-15: "I press enter on it and I
            // get silence"). The screen's whole job is to let a player learn
            // the cue before it matters, so here it plays above the road's
            // ceiling and holds long enough to register as a sound rather
            // than a hiss.
            &[Cue::new("poi/weigh_station_lane").volume(1.0).hold_s(5.0)],
            "The sound that swells as you come up on an open scale. You must pull into an \
             open scale. Drive past one and enforcement comes after you. On \
             the road it comes up under the engine rather than over it, so \
             it is quieter there than it is here.",
        ),
        SoundEntry::new(
            "Spike strip",
            &[Cue::new("events/spike_strip").volume(1.0)],
            "The end of a pursuit. If you are hearing this, running from the \
             lights has already gone as badly as it can go.",
        ),
        SoundEntry::new(
            "CB chatter",
            &[Cue::new("events/cb_radio_chatter")],
            "The squelch of a CB call ending, played with what another \
             driver passed on: enforcement, wrecks, work zones. The report \
             says how sure it is, it is sometimes out of date, and it never \
             claims the road is clear.",
        ),
    ],
};

const LOAD: SoundCategory = SoundCategory {
    name: "The load",
    entries: &[
        SoundEntry::new(
            "Drop and hook at pickup",
            &[Cue::new(FreightHandling::SwapLoaded.cue()).stoppable()],
            "At the drop yard, you leave an empty trailer and hook the loaded one.",
        ),
        SoundEntry::new(
            "Drop and hook at delivery",
            &[Cue::new(FreightHandling::SwapEmpty.cue()).stoppable()],
            "At the receiver's drop yard, you leave the loaded trailer and hook an empty.",
        ),
        SoundEntry::new(
            "Loading at the dock",
            &[Cue::new(FreightHandling::FreightLoad.cue()).stoppable()],
            "The shipper puts freight on the trailer while you wait at the dock.",
        ),
        SoundEntry::new(
            "Unloading at the dock",
            &[Cue::new(FreightHandling::FreightUnload.cue()).stoppable()],
            "The receiver takes freight off the trailer while you wait at the dock.",
        ),
        SoundEntry::new(
            "Loading a tank trailer",
            &[Cue::new(FreightHandling::BulkLoad.cue()).stoppable()],
            "The shipper pumps liquid cargo into the tank trailer.",
        ),
        SoundEntry::new(
            "Unloading a tank trailer",
            &[Cue::new(FreightHandling::BulkUnload.cue()).stoppable()],
            "The receiver pumps liquid cargo out of the tank trailer.",
        ),
        SoundEntry::new(
            "Loading cattle",
            &[Cue::new(FreightHandling::CattleLoad.cue()).stoppable()],
            "Cattle walk up the chute into the trailer.",
        ),
        SoundEntry::new(
            "Unloading cattle",
            &[Cue::new(FreightHandling::CattleUnload.cue()).stoppable()],
            "Cattle walk out of the trailer at the receiver's chute.",
        ),
        SoundEntry::new(
            "Surge",
            &[Cue::new("vehicle/liquid_wash").volume(0.55).hold_s(3.0)],
            "Liquid running back and forth inside a tank trailer. It builds \
             while you brake or accelerate and it pushes the truck after you \
             have stopped doing whatever started it.",
        )
        .when("Liquid bulk freight in a tank trailer only."),
        SoundEntry::new(
            "Surge strike",
            &[Cue::new("vehicle/liquid_hit").volume(0.85)],
            "The load hitting the front or back of the tank. It shoves the \
             truck along its length, which is why a smooth bore tank is \
             braked early and gently rather than late and hard.",
        )
        .when("Liquid bulk freight in a tank trailer only."),
        SoundEntry::new(
            "Surge strike, sideways",
            &[Cue::new("vehicle/liquid_hit_lateral").volume(0.85)],
            "The load hitting the side of the tank. It sounds different from the front and \
             back strike because this is the one that rolls trucks. It \
             arrives after you have already turned or changed lanes.",
        )
        .when("Liquid bulk freight in a tank trailer only."),
    ],
};

pub const CATALOG: &[SoundCategory] = &[
    LANE,
    AIR,
    ENGINE_BRAKE,
    RAMPS,
    HAZARDS,
    ENFORCEMENT,
    LOAD,
    WINDSHIELD,
    CAB_EQUIPMENT,
    ROAD_WEATHER,
    MONO_DIRECTIONS,
];

/// Every entry, in catalog order.
pub fn catalog_entries() -> impl Iterator<Item = &'static SoundEntry> {
    CATALOG.iter().flat_map(|category| category.entries.iter())
}

/// The catalog entry with this canonical spoken noun, or `None`.
///
/// The recipe -- key, volume, pan -- lives here, so anything that plays a
/// cue by the name it teaches under plays it exactly as the Learn game
/// sounds screen does.
pub fn entry_by_name(name: &str) -> Option<&'static SoundEntry> {
    catalog_entries().find(|entry| entry.name == name)
}

/// Every sound key the catalog plays, fallbacks included.
pub fn catalog_keys() -> std::collections::BTreeSet<&'static str> {
    let mut keys = std::collections::BTreeSet::new();
    for entry in catalog_entries() {
        for cue in entry.plays {
            keys.insert(cue.key);
            if !cue.fallback.is_empty() {
                keys.insert(cue.fallback);
            }
        }
    }
    keys
}

mod excluded;
pub use excluded::{AWAITING_RECORDINGS, SELF_EXPLANATORY};

/// Whether `key` is named by `list`, exactly or by a folder glob ("a/*")
/// on any of its parent folders.
fn listed(list: &[(&str, &str)], key: &str) -> bool {
    if list.iter().any(|(k, _)| *k == key) {
        return true;
    }
    key.match_indices('/').any(|(at, _)| {
        let glob = format!("{}/*", &key[..at]);
        list.iter().any(|(k, _)| *k == glob)
    })
}

/// Whether `key` is deliberately left out of the catalog.
pub fn is_excluded(key: &str) -> bool {
    listed(SELF_EXPLANATORY, key)
}

/// Whether `key` waits on a recording before it can be taught.
pub fn is_awaiting_recording(key: &str) -> bool {
    listed(AWAITING_RECORDINGS, key)
}

#[cfg(test)]
mod coverage;
#[cfg(test)]
mod tests;
