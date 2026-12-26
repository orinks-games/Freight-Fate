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
                Cue::new("cab/wiper_swipe_low_a")
                    .volume(0.28)
                    .fallback("cab/wiper_swipe"),
                Cue::new("cab/wiper_swipe_low_b")
                    .volume(0.28)
                    .delay_s(1.4)
                    .fallback("cab/wiper_swipe"),
            ],
            "Two wet sweeps at low speed.",
        ),
        SoundEntry::new(
            "Wet wipers, high",
            &[
                Cue::new("cab/wiper_swipe_high_a")
                    .volume(0.40)
                    .fallback("cab/wiper_swipe"),
                Cue::new("cab/wiper_swipe_high_b")
                    .volume(0.40)
                    .delay_s(0.75)
                    .fallback("cab/wiper_swipe"),
            ],
            "Closely spaced swipes across wet glass.",
        ),
        SoundEntry::new(
            "Dry wipers, low",
            &[
                Cue::new("cab/wiper_squeak_low_a")
                    .volume(0.55)
                    .fallback("cab/wiper_squeak"),
                Cue::new("cab/wiper_squeak_low_b")
                    .volume(0.55)
                    .delay_s(1.4)
                    .fallback("cab/wiper_squeak"),
            ],
            "Slow squeaks from blades moving across dry glass.",
        ),
        SoundEntry::new(
            "Dry wipers, high",
            &[
                Cue::new("cab/wiper_squeak_high_a")
                    .volume(0.55)
                    .fallback("cab/wiper_squeak"),
                Cue::new("cab/wiper_squeak_high_b")
                    .volume(0.55)
                    .delay_s(0.75)
                    .fallback("cab/wiper_squeak"),
            ],
            "Quick squeaks from blades moving across dry glass.",
        ),
        SoundEntry::new(
            "Light rain on the windshield",
            &[Cue::new("cab/rain_glass_light")
                .volume(0.28)
                .rate(0.92)
                .hold_s(3.0)],
            "Light drops tapping the windshield.",
        ),
        SoundEntry::new(
            "Heavy rain on the windshield",
            &[Cue::new("cab/rain_glass_medium")
                .volume(0.40)
                .rate(0.94)
                .hold_s(3.0)],
            "A fast wash of rain across the windshield.",
        ),
        SoundEntry::new(
            "Storm rain on the windshield",
            &[Cue::new("cab/rain_glass_heavy")
                .volume(0.50)
                .rate(0.95)
                .hold_s(3.0)],
            "A hard, steady battering of storm rain on the windshield.",
        ),
        SoundEntry::new(
            "Freezing rain on the windshield",
            &[Cue::new("cab/rain_glass_ice")
                .volume(0.28)
                .rate(0.92)
                .hold_s(3.0)],
            "Sharp ice pellets hitting the windshield.",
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
                Cue::new("cab/fan")
                    .volume(0.60)
                    .rate(1.15)
                    .delay_s(3.2)
                    .hold_s(1.6),
            ],
            "The cab blower running at low, medium, then high speed.",
        ),
        SoundEntry::new(
            "Auxiliary power unit",
            &[
                Cue::new("vehicle/apu_start").volume(0.35).stoppable(),
                Cue::new("vehicle/apu_diesel")
                    .volume(0.235)
                    .delay_s(1.05)
                    .hold_s(3.0),
                Cue::new("vehicle/apu_stop")
                    .volume(0.35)
                    .delay_s(4.05)
                    .stoppable(),
            ],
            "The auxiliary diesel cranking, idling, and winding down.",
        ),
        SoundEntry::new(
            "Reefer holding temperature",
            &[Cue::new("vehicle/reefer_unit").volume(0.18).hold_s(3.0)],
            "The trailer cooler humming between compressor cycles.",
        ),
        SoundEntry::new(
            "Reefer compressor working",
            &[
                Cue::new("vehicle/reefer_engage").volume(0.22).stoppable(),
                Cue::new("vehicle/reefer_compressor")
                    .volume(0.26)
                    .hold_s(3.0),
            ],
            "A click as the compressor engages, followed by its steady running sound.",
        ),
        SoundEntry::new(
            "Turbo boost and release",
            &[
                Cue::new("vehicle/turbo_spool").volume(0.28).hold_s(2.0),
                Cue::new("vehicle/turbo_blowoff").volume(0.40).delay_s(2.06),
            ],
            "The turbo whistling under load, followed by the brief hiss of boost release.",
        ),
    ],
};

pub(super) const ROAD_WEATHER: SoundCategory = SoundCategory {
    name: "Weather and road surface",
    entries: &[
        SoundEntry::new(
            "Tire tread hum",
            &[Cue::new("vehicle/tread_hum")
                .volume(0.70)
                .rate(1.06)
                .hold_s(3.0)],
            "The steady hum of tire tread at highway speed.",
        ),
        SoundEntry::new(
            "Tire spray",
            &[Cue::new("vehicle/tire_spray")
                .volume(0.44)
                .rate(1.07)
                .hold_s(3.0)],
            "The watery hiss of tires throwing up spray.",
        ),
        SoundEntry::new(
            "Light rain outside",
            &[Cue::new("weather/rain_light").hold_s(3.0)],
            "The patter of light rain outside the cab.",
        ),
        SoundEntry::new(
            "Heavy rain outside",
            &[Cue::new("weather/rain_heavy").hold_s(3.0)],
            "A dense wash of rain outside the cab.",
        ),
        SoundEntry::new(
            "Freezing rain outside",
            &[Cue::new("weather/rain_ice").hold_s(3.0)],
            "Freezing rain pattering outside the cab.",
        ),
        SoundEntry::new(
            "Snow wind",
            &[Cue::new("weather/snow_wind").hold_s(3.0)],
            "Wind gusting during snowfall.",
        ),
        SoundEntry::new(
            "Strong wind",
            &[Cue::new("weather/wind").volume(0.9).hold_s(3.0)],
            "Strong wind rushing around the cab.",
        ),
        SoundEntry::new(
            "Thunder",
            &[Cue::new("weather/thunder")],
            "A roll of distant thunder.",
        ),
    ],
};

pub(super) const MONO_DIRECTIONS: SoundCategory = SoundCategory {
    name: "Mono directions",
    entries: &[
        SoundEntry::new(
            "Mono direction left",
            &[Cue::new("guide/mono_left").volume(0.58)],
            "One centered low tap marks the left side in Mono.",
        ),
        SoundEntry::new(
            "Mono direction right",
            &[Cue::new("guide/mono_right").volume(0.58)],
            "Two centered higher taps mark the right side in Mono.",
        ),
    ],
};
