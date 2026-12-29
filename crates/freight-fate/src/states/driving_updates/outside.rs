//! The beds outside the truck each frame: birds or insects, and a river
//! under the bridge, each heard through the glass or clear through the open
//! driver window.
//!
//! Pure ambience (see `ff_core::sim::outside`): nothing here is spoken. Each
//! bed is two copies started together and kept running for as long as the
//! bed lasts, one of them at zero if need be, so moving the glass is a
//! crossfade of two aligned recordings.

use ff_core::sim::outside::wildlife::{Wildlife, WildlifeContext, WildlifeFrame};
use ff_core::sim::outside::{
    bed_mix, scene_bed, Bed, BedFader, DayPhase, OutsideConditions, OutsideScene, Water,
    NATURE_LEVEL, RIVER, RIVER_HOLD_S, RIVER_SPAN_MI, SCENE_FADE_S, WATER_FADE_IN_S,
    WATER_FADE_OUT_S, WATER_LEVEL,
};
use ff_core::sim::river_crossing::RouteRiver;

use crate::app::GameContext;
use crate::audio::{
    Audio, CH_NATURE_OPEN, CH_NATURE_SEALED, CH_WATER_OPEN, CH_WATER_SEALED, CH_WILDLIFE,
};
use crate::states::driving::DrivingState;
use crate::states::driving_traffic_sounds::TRAFFIC_BED_PEAK;

/// How quickly a bed's loops go when there is nothing left to play.
const STOP_FADE_MS: u32 = 100;

/// What the outside beds hold between frames.
#[derive(Clone, Debug, Default)]
pub struct OutsideAudio {
    pub scene: OutsideScene,
    pub nature: BedFader,
    pub river: BedFader,
    river_gain: f64,
    nature_mask: f64,
    temperature_c: Option<f64>,
    wildlife: Wildlife,
}

impl OutsideAudio {
    pub fn new(trip_seed: i64) -> Self {
        Self {
            wildlife: Wildlife::new(trip_seed),
            ..Self::default()
        }
    }

    pub(crate) fn interrupt_wildlife(&mut self) {
        self.wildlife.interrupt();
    }

    /// The temperature the scene was last judged on.
    pub fn temperature_c(&self) -> Option<f64> {
        self.temperature_c
    }
}

impl DrivingState {
    /// Called in `update_audio` after `update_cab_audio`, which moves the
    /// glass this frame's mix follows.
    pub fn update_outside_audio(&mut self, ctx: &mut GameContext, dt: f64) {
        // Read fresh each frame: a staged or resumed drive moves its clock
        // after the first frame, and a reading held from before that judged
        // the first seconds on the wrong hour. The scene's hysteresis keeps
        // a wobbling reading from flapping the bed.
        self.outside.temperature_c = self.trip.weather.temperature_c();
        let now = OutsideConditions {
            phase: DayPhase::at_hour(self.trip.local_hour()),
            temperature_c: self.outside.temperature_c,
            weather: self.trip.weather.current,
        };
        let environment = self.wildlife_context(ctx, now);
        let o = &mut self.outside;
        o.scene = o.scene.next(now);
        let want = scene_bed(o.scene);
        o.nature = o.nature.next(want, dt, SCENE_FADE_S, SCENE_FADE_S);
        // The trip moves the water with the river's name
        // (`Trip::check_rivers`), so the two never disagree.
        let river = self.trip.river.water.is_over().then_some(RIVER);
        o.river = o.river.next(river, dt, WATER_FADE_IN_S, WATER_FADE_OUT_S);
        let crossing = self.trip.river.river.and_then(|i| self.trip.rivers.get(i));
        let target = river_bed_gain(
            self.trip.position_mi,
            self.trip.river.water,
            self.trip.bridge.over_water(),
            crossing,
        );
        // Two nearby spans can exchange the nearest shore in a single frame.
        // Ease that change without restarting either side of the glass.
        let response = if target > o.river_gain { 0.08 } else { 0.28 };
        o.river_gain += (target - o.river_gain) * (1.0 - (-dt.max(0.0) / response).exp());

        let mix = self.world_audio_blend.mix();
        let exposure = mix.nature_exposure(self.cab.glass());
        let pan = mix.nature_pan();
        let speed = self.trip.truck.velocity_mps;
        // Let the same birds recede into town or under passing traffic.
        // Keep the night chorus audible as a time-of-day cue, including
        // through closed glass. The two window recordings stay in step.
        let activity = if environment.rural {
            environment.traffic.clamp(0.0, 1.0) * 0.65
        } else {
            1.0
        };
        let change = dt.max(0.0) / 2.0;
        o.nature_mask += (activity - o.nature_mask).clamp(-change, change);
        let depth = if o.nature.bed == Some(ff_core::sim::outside::INSECTS) {
            0.25
        } else {
            0.62
        };
        let (nature, river) = (o.nature, o.river);
        play_bed(
            ctx,
            (CH_NATURE_SEALED, CH_NATURE_OPEN),
            nature,
            NATURE_LEVEL * (1.0 - depth * o.nature_mask),
            exposure,
            pan,
            speed,
        );
        // The tires do not cover the river: it is short, and it is the point.
        play_bed(
            ctx,
            (CH_WATER_SEALED, CH_WATER_OPEN),
            river,
            WATER_LEVEL * o.river_gain,
            exposure,
            pan,
            speed,
        );
        sync_wildlife(
            ctx.audio.as_mut(),
            &mut self.outside.wildlife,
            environment,
            dt,
        );
    }

    fn wildlife_context(
        &self,
        ctx: &GameContext,
        conditions: OutsideConditions,
    ) -> WildlifeContext {
        let mile = self.trip.position_mi;
        let through_streets = self.trip.is_facility_approach_route()
            || self.surface_chain
            || self.departure_chain
            || self.stop_chain.is_some();
        let town = self
            .trip
            .entered_zone
            .as_ref()
            .is_some_and(|zone| ff_core::sim::trip::is_street_zone_reason(&zone.reason));
        let rural = !through_streets && !town;
        let wooded = self.trip.weather.climate.starts_with("northern_forest")
            || self.trip.landmarks.iter().any(|landmark| {
                matches!(landmark.category.as_str(), "national_forest" | "wilderness")
                    && (landmark.at_mi - mile).abs() <= 1.0
            });
        WildlifeContext {
            conditions,
            rural,
            wooded,
            near_water: self.trip.river.water.is_over(),
            quiet_stop: self.at_parked_poi() && self.trip.truck.parking_brake,
            enabled: !ctx.co_driver_fast_forward,
            speed_mps: self.trip.truck.velocity_mps,
            traffic: self.traffic_bed_target() / TRAFFIC_BED_PEAK,
            glass: self
                .world_audio_blend
                .mix()
                .nature_exposure(self.cab.glass()),
        }
    }
}

/// Follow both banks, including point crossings saved without a far bank.
/// The trip owns the name and lifetime. The bed fader handles the final tail.
fn river_bed_gain(
    position_mi: f64,
    water: Water,
    on_bridge: bool,
    crossing: Option<&RouteRiver>,
) -> f64 {
    const FAR_BANK: f64 = 0.65;
    const TAIL: f64 = 0.12;
    let Water::Over { hold_s } = water else {
        return TAIL;
    };
    if hold_s < RIVER_HOLD_S {
        return TAIL + (FAR_BANK - TAIL) * (hold_s / RIVER_HOLD_S).powi(2);
    }
    // A mapped bridge can continue past the water's last known point.
    let Some(span) = crossing.filter(|_| !on_bridge) else {
        return 1.0;
    };
    let start = span.at_mi;
    let end = span.to_mi.max(start);
    let smooth = |miles: f64| {
        let t = (miles / RIVER_SPAN_MI).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    if position_mi < start {
        1.0 - smooth(start - position_mi)
    } else {
        1.0 - (1.0 - FAR_BANK) * smooth(position_mi - end)
    }
}

pub(crate) fn sync_wildlife(
    audio: &mut dyn Audio,
    wildlife: &mut Wildlife,
    mut environment: WildlifeContext,
    dt: f64,
) {
    environment.enabled &= audio
        .mix()
        .is_none_or(|mix| mix.outside > 0.0 && mix.master > 0.0);
    match wildlife.next(environment, dt) {
        WildlifeFrame::Quiet => {}
        WildlifeFrame::Start(voice) => {
            if audio.has_asset(voice.call.key()) {
                audio.start_tracked_once(CH_WILDLIFE, voice.call.key(), voice.gain);
                audio.set_traffic_position(CH_WILDLIFE, voice.pan, Some(voice.azimuth));
            }
        }
        WildlifeFrame::Move(voice) => {
            audio.set_loop_volume(CH_WILDLIFE, voice.gain);
            audio.set_traffic_position(CH_WILDLIFE, voice.pan, Some(voice.azimuth));
        }
        WildlifeFrame::Stop => audio.stop_loop_with(CH_WILDLIFE, 90),
    }
}

/// Both copies of a fader's bed at the frame's mix, or both stopped.
fn play_bed(
    ctx: &mut GameContext,
    (sealed_ch, open_ch): (u32, u32),
    fader: BedFader,
    level: f64,
    exposure: f64,
    pan: f64,
    speed: f64,
) {
    let Some(bed) = fader.bed else {
        ctx.audio.stop_loop_with(sealed_ch, STOP_FADE_MS);
        ctx.audio.stop_loop_with(open_ch, STOP_FADE_MS);
        return;
    };
    let Bed { open, sealed, .. } = bed;
    let (open_mask, sealed_mask) = bed.road_masks(speed);
    let mix = bed_mix(level * fader.level, exposure, open_mask, sealed_mask);
    // Same key as last frame: the backend only moves the level.
    ctx.audio.start_loop_with(sealed_ch, sealed, mix.sealed, 0);
    ctx.audio.start_loop_with(open_ch, open, mix.open, 0);
    ctx.audio.set_loop_pan(open_ch, pan);
}
