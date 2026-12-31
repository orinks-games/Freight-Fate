//! The trip owns train timing. Drain its one-shots once per frame, including
//! silent frames, so a resume or a volume change cannot replay old impacts.

use crate::app::GameContext;
use crate::audio::TrainMix;
use crate::states::driving::DrivingState;

impl DrivingState {
    pub fn update_train_sounds(&mut self, ctx: &mut GameContext, _dt: f64) {
        // The next speech decision can be for a different crossing. Scene v1
        // cannot confirm that its warning reached the driver. Keep both
        // safety calls at every speech level, even while effects are playing.
        self.train_sounds_audible = false;
        if ctx.co_driver_fast_forward
            || !ctx.settings.master_volume.is_finite()
            || ctx.settings.master_volume <= 0.0
            || ctx.settings.trains_volume <= 0.0
        {
            self.reset_train_sounds(ctx);
            return;
        }
        let events = self.trip.take_train_events();
        ctx.audio.train_scene(
            self.trip.train_scene(),
            &events,
            TrainMix {
                window: self.cab.glass(),
                volume: ctx.settings.trains_volume,
                ..Default::default()
            },
        );
    }

    /// End gate travel and horn tails too, even if a train is still nearby.
    pub fn reset_train_sounds(&mut self, ctx: &mut GameContext) {
        self.train_sounds_audible = false;
        let _ = self.trip.take_train_events();
        ctx.audio
            .train_scene(&Default::default(), &[], TrainMix::default());
    }
}
