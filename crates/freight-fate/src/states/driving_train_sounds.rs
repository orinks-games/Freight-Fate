//! Train and crossing sounds, from the trip's train scene.
//!
//! The sound side owns this file (`docs/train-sound-handoff.md`, "Hooks").
//! It reads `self.trip.train_scene()` and `self.trip.take_train_events()`
//! each frame and the "Trains" and "Trains volume" settings. Until it is
//! filled, trains make no sound and the one-shots are dropped each frame so
//! none piles up.

use crate::app::GameContext;
use crate::states::driving::DrivingState;

impl DrivingState {
    /// Called once a frame, straight after `update_traffic_sounds`.
    pub fn update_train_sounds(&mut self, _ctx: &mut GameContext, _dt: f64) {
        let _ = self.trip.take_train_events();
    }

    /// Called wherever the drive silences its positioned sounds: a pause, a
    /// rest, the end of the drive.
    pub fn reset_train_sounds(&mut self, _ctx: &mut GameContext) {}
}
