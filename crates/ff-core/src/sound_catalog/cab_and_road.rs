//! Windshield conditions and mono direction cues.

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
            "Dry wiper squeak",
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
            "Light rain on the windshield",
            &[Cue::new("cab/rain_glass_light")
                .fallback("cab/drops_light")
                .volume(0.28)
                .rate(0.92)
                .hold_s(3.0)],
            "Light drops tapping the windshield.",
        ),
        SoundEntry::new(
            "Heavy rain on the windshield",
            &[Cue::new("cab/rain_glass_medium")
                .fallback("cab/drops_medium")
                .volume(0.40)
                .rate(0.94)
                .hold_s(3.0)],
            "A fast wash of rain across the windshield.",
        ),
        SoundEntry::new(
            "Freezing rain on the windshield",
            &[Cue::new("cab/rain_glass_ice")
                .fallback("cab/drops_ice")
                .volume(0.28)
                .rate(0.92)
                .hold_s(3.0)],
            "Sharp ice pellets hitting the windshield.",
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
