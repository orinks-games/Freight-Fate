//! What cab equipment, changing road conditions and mono directions sound like.

use super::{Cue, SoundCategory, SoundEntry};

// The glass cues are synthesized in cab_sounds.rs and played once per
// change at 0.6, centred, with the spoken line the windshield readout uses
// (states/driving_updates/cab.rs). Under quiet driving speech the sound is
// the whole message.
pub(super) const WINDSHIELD: SoundCategory = SoundCategory {
    name: "Windshield",
    entries: &[
        SoundEntry::new(
            "Windshield frosting",
            &[Cue::new("cab/frost_cue").volume(0.6)],
            "A dry crackle with small icy pings. Frost is forming on the \
             glass, and the road gets harder to see. Run the heat with the \
             fan on and the window up to clear it.",
        )
        .when(
            "Below freezing, with the fan off, on air conditioning, or with \
             the driver window open. Automatic climate keeps it away.",
        ),
        SoundEntry::new(
            "Windshield fogging",
            &[Cue::new("cab/fog_cue").volume(0.6)],
            "A soft, misty swell. The inside of the glass is fogging up. Turn \
             the fan on, with heat or air conditioning, to clear it.",
        )
        .when(
            "Cold, wet weather with the fan off. Automatic climate keeps it \
             away.",
        ),
        SoundEntry::new(
            "Windshield clear",
            &[Cue::new("cab/glass_clear").volume(0.6)],
            "A rush of air and a gentle rising two-note tone. The frost or \
             fog has cleared, and the road is easy to see again.",
        ),
        SoundEntry::new(
            "Wet wipers, low",
            &[
                Cue::new("cab/wiper_swipe_low_a").volume(0.28).fallback("cab/wiper_swipe"),
                Cue::new("cab/wiper_swipe_low_b").volume(0.28).delay_s(1.4).fallback("cab/wiper_swipe"),
            ],
            "Two wet sweeps at low speed. Use low when rain returns to the glass between intermittent sweeps.",
        ),
        SoundEntry::new(
            "Wet wipers, high",
            &[
                Cue::new("cab/wiper_swipe_high_a").volume(0.40).fallback("cab/wiper_swipe"),
                Cue::new("cab/wiper_swipe_high_b").volume(0.40).delay_s(0.75).fallback("cab/wiper_swipe"),
            ],
            "The closer-spaced wet sweeps show the wipers are on high. Use them if heavy rain covers the glass between low sweeps.",
        ),
        SoundEntry::new(
            "Dry wipers, low",
            &[
                Cue::new("cab/wiper_squeak_low_a").volume(0.55).fallback("cab/wiper_squeak"),
                Cue::new("cab/wiper_squeak_low_b").volume(0.55).delay_s(1.4).fallback("cab/wiper_squeak"),
            ],
            "The blades squeak as they grip dry glass. Turn the wipers off once the glass is clear.",
        ),
        SoundEntry::new(
            "Dry wipers, high",
            &[
                Cue::new("cab/wiper_squeak_high_a").volume(0.55).fallback("cab/wiper_squeak"),
                Cue::new("cab/wiper_squeak_high_b").volume(0.55).delay_s(0.75).fallback("cab/wiper_squeak"),
            ],
            "Quick dry squeaks mean the wipers are still on high. Turn them off once the glass is clear.",
        ),
        SoundEntry::new(
            "Light rain on the windshield",
            &[Cue::new("cab/rain_glass_light").volume(0.28).rate(0.92).hold_s(3.0)],
            "Light drops hitting the glass. Use intermittent or low wipers if water begins to build up.",
        ),
        SoundEntry::new(
            "Heavy rain on the windshield",
            &[Cue::new("cab/rain_glass_medium").volume(0.40).rate(0.94).hold_s(3.0)],
            "A faster wash on the glass. Increase wiper speed if it builds back up between sweeps.",
        ),
        SoundEntry::new(
            "Storm rain on the windshield",
            &[Cue::new("cab/rain_glass_heavy").volume(0.50).rate(0.95).hold_s(3.0)],
            "A hard, steady battering in a thunderstorm. High wipers help, and lower speed gives you time to react.",
        ),
        SoundEntry::new(
            "Freezing rain on the windshield",
            &[Cue::new("cab/rain_glass_ice").volume(0.28).rate(0.92).hold_s(3.0)],
            "Sharp ice pellets hitting the glass. Use the heater and blower to clear frost and go easy on the wheel and brakes.",
        ),
    ],
};

pub(super) const CAB_EQUIPMENT: SoundCategory = SoundCategory {
    name: "Cab and trailer equipment",
    entries: &[
        SoundEntry::new(
            "Cab blower speeds",
            &[
                Cue::new("cab/fan").volume(0.25).rate(0.85).hold_s(1.5),
                Cue::new("cab/fan").volume(0.40).delay_s(1.6).hold_s(1.5),
                Cue::new("cab/fan").volume(0.60).rate(1.15).delay_s(3.2).hold_s(1.6),
            ],
            "Low, medium, then high blower. Run it with heat for frost or with heat or air conditioning for fog.",
        )
        .when("The tractor engine or the auxiliary power unit must supply power."),
        SoundEntry::new(
            "Auxiliary power unit",
            &[Cue::new("vehicle/apu_diesel").volume(0.235).hold_s(3.0)],
            "The small diesel can run the cab blower with the tractor engine off. Turn it off when you no longer need it.",
        ),
        SoundEntry::new(
            "Reefer holding temperature",
            &[Cue::new("vehicle/reefer_unit").volume(0.18).hold_s(3.0)],
            "The trailer cooler is running while the compressor is between cycles. Leave it on for temperature-controlled freight.",
        ),
        SoundEntry::new(
            "Reefer compressor working",
            &[Cue::new("vehicle/reefer_compressor").volume(0.26).hold_s(3.0)],
            "This extra sound over the cooler means it is actively cooling or heating the trailer. Check the trailer status if temperature stops returning to target.",
        ),
        SoundEntry::new(
            "Turbo boost and release",
            &[
                Cue::new("vehicle/turbo_spool").volume(0.28).hold_s(2.0),
                Cue::new("vehicle/turbo_blowoff").volume(0.40).delay_s(2.06),
            ],
            "The turbo whistles while the engine pulls hard. The short release means boost drops as you lift or shift. Listen for the whistle to build again as you accelerate.",
        )
        .when("Most audible when climbing, accelerating hard, or driving with the window open."),
    ],
};

pub(super) const ROAD_WEATHER: SoundCategory = SoundCategory {
    name: "Weather and road surface",
    entries: &[
        SoundEntry::new(
            "Tire tread hum",
            &[Cue::new("vehicle/tread_hum").volume(0.70).rate(1.06).hold_s(3.0)],
            "The tire tread grows louder at highway speed. It is a steady road sound beneath the shorter strip and gravel cues.",
        ),
        SoundEntry::new(
            "Tire spray",
            &[Cue::new("vehicle/tire_spray").volume(0.44).rate(1.07).hold_s(3.0)],
            "A watery hiss as the tires throw up spray. It can linger after rain stops. Check the road conditions before increasing speed.",
        ),
        SoundEntry::new(
            "Light rain outside",
            &[Cue::new("weather/rain_light").hold_s(3.0)],
            "The exterior rain bed. Allow more room to brake than on dry pavement.",
        ),
        SoundEntry::new(
            "Heavy rain outside",
            &[Cue::new("weather/rain_heavy").hold_s(3.0)],
            "Heavy rain outside the truck. Visibility and grip are reduced, so slow before bends and avoid sharp inputs.",
        ),
        SoundEntry::new(
            "Freezing rain outside",
            &[Cue::new("weather/rain_ice").hold_s(3.0)],
            "Freezing rain outside. Expect very little grip. Slow early and use the throttle, brakes, and steering gently.",
        ),
        SoundEntry::new(
            "Snow wind",
            &[Cue::new("weather/snow_wind").hold_s(3.0)],
            "The windy bed of snowfall. Slow down and allow more stopping distance on snow.",
        ),
        SoundEntry::new(
            "Strong wind",
            &[Cue::new("weather/wind").volume(0.9).hold_s(3.0)],
            "Wind around the cab. Gusts can move the trailer, so reduce speed and make gentle steering corrections.",
        ),
        SoundEntry::new(
            "Thunder",
            &[Cue::new("weather/thunder")],
            "Thunder confirms a storm. Wipers help the glass, and more following distance gives you room on the wet road.",
        ),
    ],
};

pub(super) const MONO_DIRECTIONS: SoundCategory = SoundCategory {
    name: "Mono directions",
    entries: &[
        SoundEntry::new(
            "Mono direction left",
            &[Cue::new("guide/mono_left").volume(0.58)],
            "One low tap marks the left side. The cue plays in the center.",
        )
        .when("While driving in Mono listening mode."),
        SoundEntry::new(
            "Mono direction right",
            &[Cue::new("guide/mono_right").volume(0.58)],
            "Two higher taps mark the right side. The cue plays in the center.",
        )
        .when("While driving in Mono listening mode."),
    ],
};
