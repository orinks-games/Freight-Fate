//! The grounded road-hazard catalog (the hazard half of
//! `freight_fate/sim/trip_models.py`): each hazard tagged with the
//! conditions under which it is plausible, and the eligibility filter that
//! draws only what the region, weather, terrain and hour allow.

use crate::sim::hos::time_of_day;
use crate::sim::weather::WeatherKind;

const CROSSWIND_REGIONS: &[&str] = &[
    "southern_plains",
    "heartland",
    "great_basin",
    "desert_southwest",
    "rockies",
];
const WET: &[WeatherKind] = &[
    WeatherKind::Rain,
    WeatherKind::HeavyRain,
    WeatherKind::Thunderstorm,
];
const HEAVY_WET: &[WeatherKind] = &[WeatherKind::HeavyRain, WeatherKind::Thunderstorm];
const WILDLIFE_TIMES: [&str; 3] = ["dawn", "dusk", "night"];

/// Where a dodge can go from the truck's own lane, as the hazard call names
/// it (owner, 2026-09-01, on I-90 with adaptive cruise on: "Change lanes or
/// brake!" left a blind driver guessing whether a lane change was even
/// possible, and the game already knew).
///
/// Read by `Trip::open_side_at` against the same rules a lane change is
/// refused by -- the lane exists, is not coned off, and no vehicle holds it
/// over the window the tap change takes -- so the call never names a lane the
/// dodge would refuse. A hazard with no open side is not dodgeable at all:
/// same "Brake!" family, same window, as a one-lane road.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenSide {
    Left,
    Right,
    Either,
    Neither,
}

impl OpenSide {
    pub fn from_sides(left: bool, right: bool) -> OpenSide {
        match (left, right) {
            (true, true) => OpenSide::Either,
            (true, false) => OpenSide::Left,
            (false, true) => OpenSide::Right,
            (false, false) => OpenSide::Neither,
        }
    }

    /// Whether there is anywhere at all to send the dodge.
    pub fn is_open(self) -> bool {
        self != OpenSide::Neither
    }

    /// The lane a pass takes, as a step from the truck's lane: `1` is one
    /// lane left (lane 0 is the right lane), `-1` one lane right. Left
    /// wherever left is open, the side traffic passes on; right only where
    /// it is the one lane open.
    pub fn pass_step(self) -> Option<i64> {
        match self {
            OpenSide::Left | OpenSide::Either => Some(1),
            OpenSide::Right => Some(-1),
            OpenSide::Neither => None,
        }
    }

    /// The lane answer, in the L key's own words ("Open on your left.", see
    /// docs/ontology.md), so the call and the readout never disagree. It
    /// names the side, never the lane: on a road five wide "the third lane"
    /// is a sum to do in the middle of a hazard, and "on your left" is not
    /// (owner approved, 2026-12-09).
    pub fn spoken(self) -> &'static str {
        match self {
            OpenSide::Left => "Open on your left.",
            OpenSide::Right => "Open on your right.",
            OpenSide::Either => "Open on both sides.",
            OpenSide::Neither => "No lane open.",
        }
    }

    /// [`Self::spoken`] for a truck in `lane` of `count`. The side is the
    /// same on every road, so the lane and count no longer change it; kept
    /// so every caller asks one place.
    pub fn spoken_from(self, _lane: i64, _count: i64) -> String {
        self.spoken().to_string()
    }
}

/// One grounded road hazard and the conditions under which it can occur.
///
/// `None` on `regions`/`weather`/`terrain` means "no restriction on that
/// axis". `animal` hazards are biased to dawn, dusk, and night. `name` is the
/// short noun phrase a resolution line names this hazard by ("the deer").
///
/// `in_lane` marks a hazard that sits in YOUR lane and no other: an object
/// on the pavement, a car stopped on the shoulder, a coned-off lane. It is a
/// property of the THING, and it is deliberately not the same question as
/// whether the hazard can be dodged -- that also needs a lane to dodge into,
/// which is a property of the ROAD and the traffic on it
/// (`Trip::open_side_at`). Fog,
/// ice, a crosswind and a deer that may bolt either way are not in-lane: they
/// span the road, so no lane change answers them however many lanes there
/// are. The two are combined once, at the emitter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HazardDef {
    pub text: &'static str,
    pub weight: f64,
    pub regions: Option<&'static [&'static str]>,
    pub weather: Option<&'static [WeatherKind]>,
    pub terrain: Option<&'static [&'static str]>,
    pub animal: bool,
    pub in_lane: bool,
    /// For a thing in the lane that a truck passes slowly rather than stops
    /// for -- a mattress or a tarp it straddles, standing water it eases
    /// through, a car on the shoulder it gives room to: the speed braking
    /// alone has to reach when there is no lane to take. None is the near
    /// stop a hard object asks for (owner, 2026-10-19: too much braking).
    /// Assumed, not measured; the move-over figure follows the state laws'
    /// "slow to 20 under", taken from a 60 mph road.
    pub brake_to_mph: Option<f64>,
    /// Debris a truck takes rather than stops for (owner, 2026-11-09, after
    /// automatic braking took the truck from 65 to a near stop on I-43 for a
    /// strip of tire tread): `Small` is driven over at any speed, `Big` is
    /// taken at `BIG_DEBRIS_TAKE_MPH` or under with no damage and struck
    /// above it. `None` is a hard object: the near stop, and the full
    /// collision when the deadline lapses.
    pub debris: Option<DebrisClass>,
    /// Truck damage, in percent, for striking this debris at 65 mph. Small
    /// debris rolls for it (`SMALL_DEBRIS_STRIKE_ODDS`); big debris scales it
    /// down with speed to nothing at the take-at speed. Assumed, not
    /// measured: a road gator tears an air line or a mud flap, a ladder at
    /// highway speed goes under the bumper and into the tanks.
    pub strike_pct: f64,
    pub name: &'static str,
    /// Kept in the catalog, never drawn on the road (owner, 2026-12-29: the
    /// sudden lane closure "feels quite weird and out of place" beside the
    /// construction zones and road closures the map already carries). A
    /// retired row can still be staged by name, and a test, transcript or
    /// save that names it still finds it. Its share of the draw yields no
    /// hazard (`hazard_draw_slots`), so every other hazard comes exactly as
    /// often, and for a given seed at the same checks, as before.
    pub retired: bool,
}

/// How a thing in the lane is taken when the truck does not go around it.
/// See `HazardDef::debris`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebrisClass {
    /// Tire tread, loose junk: driven over, with a thump and a roll for
    /// minor damage. Nothing brakes for it.
    Small,
    /// A ladder, lumber, a mattress: taken at `BIG_DEBRIS_TAKE_MPH` or under
    /// for free, struck above it for damage that grows with speed.
    Big,
}

/// The speed big debris is taken at with no damage, and what braking alone
/// aims for when no lane is open. A truck driver eases off for a ladder and
/// straddles it; stopping a loaded rig on an interstate for one is the worse
/// risk (owner, 2026-11-09). Assumed, not measured.
pub const BIG_DEBRIS_TAKE_MPH: f64 = 30.0;

/// Seconds ahead small debris is called: time for a lane change with room
/// to spare, since nothing brakes for it.
pub const SMALL_DEBRIS_CALL_S: f64 = 8.0;

/// Small debris driven over at `SMALL_DEBRIS_STRIKE_MIN_MPH` or more rolls
/// this often for its `strike_pct`. Assumed: a reason to move over without
/// making the thump a punishment.
pub const SMALL_DEBRIS_STRIKE_ODDS: f64 = 0.25;
pub const SMALL_DEBRIS_STRIKE_MIN_MPH: f64 = 55.0;

/// An animal is braked for firmly in the lane, never swerved for: the
/// standard truck-driver training for a deer (owner, 2026-10-19). Braking a
/// loaded truck to a stop from highway speed does not save the animal and
/// invites the car behind into the trailer, so the brake aims at a speed
/// that buys the animal time to get across. Assumed, not measured.
pub const ANIMAL_BRAKE_TO_MPH: f64 = 35.0;

const fn hz(text: &'static str, weight: f64, name: &'static str) -> HazardDef {
    HazardDef {
        text,
        weight,
        regions: None,
        weather: None,
        terrain: None,
        animal: false,
        in_lane: false,
        brake_to_mph: None,
        debris: None,
        strike_pct: 0.0,
        name,
        retired: false,
    }
}

/// A catalog row for debris: in the lane, taken rather than stopped for.
const fn debris(
    text: &'static str,
    weight: f64,
    name: &'static str,
    class: DebrisClass,
    strike_pct: f64,
) -> HazardDef {
    HazardDef {
        in_lane: true,
        debris: Some(class),
        strike_pct,
        brake_to_mph: match class {
            DebrisClass::Small => None,
            DebrisClass::Big => Some(BIG_DEBRIS_TAKE_MPH),
        },
        ..hz(text, weight, name)
    }
}

const DEER_REGIONS: &[&str] = &[
    "northeast",
    "appalachia",
    "great_lakes",
    "upper_midwest",
    "corn_belt",
    "heartland",
    "mid_south",
    "atlantic_southeast",
    "southern_plains",
    "gulf_coast",
    "florida",
    "california",
];

pub static HAZARDS: &[HazardDef] = &[
    // Nationwide staples. Named debris, not "debris": a driver clearing a lane
    // blind needs to know WHAT is in it (Brandon, 2026-08-20). The split's
    // weights sum to the 1.2 the one generic entry carried. Big debris is
    // taken at 30; the ladder and the lumber cost the most at speed, the
    // soft things half as much.
    debris(
        "a ladder fallen from a truck in the lane",
        0.25,
        "the ladder",
        DebrisClass::Big,
        8.0,
    ),
    debris(
        "loose lumber dropped across the lane",
        0.25,
        "the lumber",
        DebrisClass::Big,
        8.0,
    ),
    debris(
        "a mattress lying in the lane",
        0.2,
        "the mattress",
        DebrisClass::Big,
        4.0,
    ),
    debris(
        "spilled cargo boxes across the lane",
        0.2,
        "the boxes",
        DebrisClass::Big,
        4.0,
    ),
    debris(
        "a shredded truck tarp in the lane",
        0.15,
        "the tarp",
        DebrisClass::Big,
        4.0,
    ),
    // Small debris: driven over. Tread is the most common clear-day draw
    // with the stopped vehicle, so this is the hazard players meet most.
    debris(
        "debris on the road",
        0.15,
        "the debris",
        DebrisClass::Small,
        2.0,
    ),
    debris(
        "retread debris from a blown tire",
        1.0,
        "the tire debris",
        DebrisClass::Small,
        2.0,
    ),
    // The move-over law in action: shift a lane away from the shoulder.
    HazardDef {
        brake_to_mph: Some(40.0),
        in_lane: true,
        ..hz(
            "a vehicle stopped on the shoulder",
            1.0,
            "the stopped vehicle",
        )
    },
    // "A slow vehicle ahead" is deliberately NOT here (owner call,
    // 2026-08-20): a slow vehicle in the flow is the traffic bubble's job.
    // Retired from the draw (owner, 2026-12-29). Roadwork and road closures
    // close lanes from the map; this one came from nowhere. The row stays so
    // it can be staged and so nothing that names it breaks.
    HazardDef {
        in_lane: true,
        retired: true,
        ..hz("a sudden lane closure", 0.8, "the lane closure")
    },
    hz(
        "stopped traffic around a fender bender",
        0.9,
        "the stopped traffic",
    ),
    // Wildlife: dawn/dusk/night, regional species.
    HazardDef {
        animal: true,
        brake_to_mph: Some(ANIMAL_BRAKE_TO_MPH),
        regions: Some(DEER_REGIONS),
        ..hz("a deer crossing the road", 1.3, "the deer")
    },
    HazardDef {
        animal: true,
        brake_to_mph: Some(ANIMAL_BRAKE_TO_MPH),
        regions: Some(&["rockies", "great_basin", "pacific_northwest"]),
        ..hz("an elk crossing the road", 1.1, "the elk")
    },
    // Named animals for the generic slot, weights summing to the 0.7 the one
    // generic entry carried.
    HazardDef {
        animal: true,
        brake_to_mph: Some(ANIMAL_BRAKE_TO_MPH),
        ..hz("a dog loose on the road", 0.2, "the dog")
    },
    HazardDef {
        animal: true,
        brake_to_mph: Some(ANIMAL_BRAKE_TO_MPH),
        ..hz("a coyote crossing the road", 0.15, "the coyote")
    },
    HazardDef {
        animal: true,
        brake_to_mph: Some(ANIMAL_BRAKE_TO_MPH),
        ..hz("loose livestock on the road", 0.15, "the livestock")
    },
    HazardDef {
        animal: true,
        brake_to_mph: Some(ANIMAL_BRAKE_TO_MPH),
        ..hz("a raccoon in the lane", 0.1, "the raccoon")
    },
    HazardDef {
        animal: true,
        brake_to_mph: Some(ANIMAL_BRAKE_TO_MPH),
        ..hz("an animal on the road", 0.1, "the animal")
    }, // honest fallback
    // Wet weather only.
    HazardDef {
        brake_to_mph: Some(35.0),
        weather: Some(WET),
        in_lane: true,
        ..hz(
            "standing water flooding the lane",
            1.1,
            "the standing water",
        )
    },
    HazardDef {
        weather: Some(HEAVY_WET),
        ..hz(
            "the trailer hydroplaning on standing water",
            1.0,
            "the hydroplaning",
        )
    },
    HazardDef {
        weather: Some(&[WeatherKind::Thunderstorm]),
        regions: Some(&[
            "southern_plains",
            "heartland",
            "corn_belt",
            "mid_south",
            "rockies",
            "great_lakes",
        ]),
        ..hz("hail hammering the windshield", 0.7, "the hail")
    },
    // Snow and ice only.
    HazardDef {
        weather: Some(&[WeatherKind::Snow]),
        ..hz("a snow squall whiting out the lane", 1.0, "the snow squall")
    },
    HazardDef {
        weather: Some(&[WeatherKind::Snow, WeatherKind::Ice]),
        ..hz("ice on the bridge deck", 1.0, "the ice")
    },
    HazardDef {
        weather: Some(&[WeatherKind::Snow, WeatherKind::Ice]),
        terrain: Some(&["mountain", "hills"]),
        ..hz("black ice on the shaded grade", 1.1, "the black ice")
    },
    // Freezing rain only.
    HazardDef {
        weather: Some(&[WeatherKind::Ice]),
        ..hz("glaze ice sheeting the whole lane", 1.3, "the glaze ice")
    },
    HazardDef {
        weather: Some(&[WeatherKind::Ice]),
        in_lane: true,
        ..hz("a car spun out on the glaze", 1.1, "the spun-out car")
    },
    // Dense fog only.
    HazardDef {
        weather: Some(&[WeatherKind::Fog]),
        ..hz("brake lights looming in dense fog", 1.2, "the brake lights")
    },
    // High wind: crosswind shove and blowing debris in open country.
    HazardDef {
        weather: Some(&[WeatherKind::Wind]),
        regions: Some(CROSSWIND_REGIONS),
        ..hz(
            "a crosswind gust shoving the trailer",
            1.2,
            "the crosswind gust",
        )
    },
    HazardDef {
        weather: Some(&[WeatherKind::Wind]),
        regions: Some(&["desert_southwest", "southern_plains", "great_basin"]),
        ..hz("a dust storm dropping visibility", 0.9, "the dust storm")
    },
    HazardDef {
        weather: Some(&[WeatherKind::Wind]),
        regions: Some(&["desert_southwest", "great_basin", "southern_plains"]),
        ..debris(
            "tumbleweeds piling in your lane",
            0.5,
            "the tumbleweeds",
            DebrisClass::Big,
            2.0,
        )
    },
    // Mountain terrain only.
    HazardDef {
        terrain: Some(&["mountain"]),
        regions: Some(&[
            "rockies",
            "appalachia",
            "great_basin",
            "pacific_northwest",
            "california",
        ]),
        in_lane: true,
        ..hz("rockfall debris on the road", 1.0, "the rockfall")
    },
    // Given room, not braked hard for on the grade it is running away on.
    HazardDef {
        terrain: Some(&["mountain"]),
        brake_to_mph: Some(40.0),
        ..hz("a runaway truck on the grade", 0.8, "the runaway truck")
    },
];

/// Whether this hazard sits in your lane alone -- the half of "can I go
/// around it" that belongs to the hazard rather than to the road.
pub fn hazard_is_in_lane(text: &str) -> bool {
    HAZARDS.iter().any(|h| h.in_lane && h.text == text)
}

/// What braking alone has to reach for this hazard, when it is less than a
/// near stop (see `HazardDef::brake_to_mph`).
pub fn hazard_brake_to_mph(text: &str) -> Option<f64> {
    HAZARDS
        .iter()
        .find(|h| h.text == text)
        .and_then(|h| h.brake_to_mph)
}

/// How this hazard is taken when the truck does not go around it; `None`
/// for a hard object. See `HazardDef::debris`.
pub fn hazard_debris(text: &str) -> Option<DebrisClass> {
    HAZARDS
        .iter()
        .find(|h| h.text == text)
        .and_then(|h| h.debris)
}

/// Truck damage, in percent, for striking this hazard at 65 mph (see
/// `HazardDef::strike_pct`); zero for anything that is not debris.
pub fn hazard_strike_pct(text: &str) -> f64 {
    HAZARDS
        .iter()
        .find(|h| h.text == text)
        .map_or(0.0, |h| h.strike_pct)
}

/// The catalog row a name or text picks out, forgiving case and a leading
/// "the": "tire debris", "the tire debris" and the row's own text all find
/// the retread row. For staging a hazard on purpose.
pub fn hazard_by_name(name: &str) -> Option<&'static HazardDef> {
    let wanted = name.trim().to_ascii_lowercase();
    let wanted = wanted.strip_prefix("the ").unwrap_or(&wanted);
    HAZARDS.iter().find(|h| {
        let short = h.name.strip_prefix("the ").unwrap_or(h.name);
        short.eq_ignore_ascii_case(wanted) || h.text.eq_ignore_ascii_case(wanted)
    })
}

/// Whether this hazard is an animal on the road.
pub fn hazard_is_animal(text: &str) -> bool {
    HAZARDS.iter().any(|h| h.animal && h.text == text)
}

/// The short noun phrase a resolution line names this hazard by; "it" for a
/// text that somehow is not in the table rather than ever failing mid-drive.
pub fn hazard_name(text: &str) -> &'static str {
    HAZARDS
        .iter()
        .find(|h| h.text == text)
        .map(|h| h.name)
        .unwrap_or("it")
}

/// The weighted draw for the current context, one slot per plausible catalog
/// row: the hazard's text, or `None` for a retired row. A retired row keeps
/// its place and its weight, so drawing it yields no hazard and the draw
/// for every other row is the one it always was. The nationwide staples
/// have no restrictions, so the list is never empty.
pub fn hazard_draw_slots(
    region: &str,
    weather: WeatherKind,
    terrain: &str,
    game_hours: f64,
) -> Vec<(Option<&'static str>, f64)> {
    let nocturnal = WILDLIFE_TIMES.contains(&time_of_day(game_hours));
    let mut out = Vec::new();
    for hazard in HAZARDS {
        if hazard.regions.is_some_and(|r| !r.contains(&region)) {
            continue;
        }
        if hazard.weather.is_some_and(|w| !w.contains(&weather)) {
            continue;
        }
        if hazard.terrain.is_some_and(|t| !t.contains(&terrain)) {
            continue;
        }
        let mut weight = hazard.weight;
        if hazard.animal {
            weight *= if nocturnal { 2.2 } else { 0.25 };
        }
        out.push(((!hazard.retired).then_some(hazard.text), weight));
    }
    out
}

/// Hazards that can be drawn in the current context, as `(text, weight)`
/// pairs: [`hazard_draw_slots`] without the retired rows.
pub fn eligible_hazards(
    region: &str,
    weather: WeatherKind,
    terrain: &str,
    game_hours: f64,
) -> Vec<(&'static str, f64)> {
    hazard_draw_slots(region, weather, terrain, game_hours)
        .into_iter()
        .filter_map(|(text, weight)| Some((text?, weight)))
        .collect()
}
